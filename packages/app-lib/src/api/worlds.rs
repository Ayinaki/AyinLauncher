use crate::data::ModLoader;
use crate::instance::get_full_path;
use crate::launcher::get_loader_version_from_profile;
use crate::server_address::{parse_server_address, resolve_server_address};
use crate::state::attached_world_data::AttachedWorldData;
use crate::state::{
    InstanceInstallStage, attached_world_data, server_join_log,
};
use crate::util::protocol_version::OLD_PROTOCOL_VERSIONS;
pub use crate::util::protocol_version::ProtocolVersion;
pub use crate::util::server_ping::{
    ServerGameProfile, ServerPlayers, ServerStatus, ServerVersion,
};
use crate::util::{io, server_ping};
use crate::{Error, ErrorKind, Result, State, launcher};
use async_minecraft_ping::ServerDescription;
use async_walkdir::WalkDir;
use async_zip::{Compression, ZipEntryBuilder};
use chrono::{DateTime, Local, TimeZone, Utc};
use either::Either;
use enumset::{EnumSet, EnumSetType};
use fs4::tokio::AsyncFileExt;
use futures::StreamExt;
use quartz_nbt::{NbtCompound, NbtTag};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::cmp::Reverse;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::Instant;
use tokio::io::AsyncWriteExt;
use tokio::task::JoinSet;
use tokio_util::compat::{
    FuturesAsyncReadCompatExt, FuturesAsyncWriteCompatExt,
};
use url::Url;

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct WorldWithInstance {
    pub instance_id: String,
    #[serde(flatten)]
    pub world: World,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct WorldBackup {
    pub filename: String,
    pub world: String,
    pub created_at: DateTime<Utc>,
    pub size: u64,
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct World {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_played: Option<DateTime<Utc>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "either::serde_untagged_optional"
    )]
    pub icon: Option<Either<PathBuf, Url>>,
    pub display_status: DisplayStatus,
    #[serde(flatten)]
    pub details: WorldDetails,
}

impl World {
    pub fn world_type(&self) -> WorldType {
        match self.details {
            WorldDetails::Singleplayer { .. } => WorldType::Singleplayer,
            WorldDetails::Server { .. } => WorldType::Server,
        }
    }

    pub fn world_id(&self) -> &str {
        match &self.details {
            WorldDetails::Singleplayer { path, .. } => path,
            WorldDetails::Server { address, .. } => address,
        }
    }
}

#[derive(
    Serialize, Deserialize, Debug, Copy, Clone, PartialEq, Eq, Hash, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum WorldType {
    #[default]
    Singleplayer,
    Server,
}

impl WorldType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Singleplayer => "singleplayer",
            Self::Server => "server",
        }
    }

    pub fn from_string(string: &str) -> Self {
        match string {
            "singleplayer" => Self::Singleplayer,
            "server" => Self::Server,
            _ => Self::Singleplayer,
        }
    }
}

#[derive(Deserialize, Serialize, EnumSetType, Debug, Default)]
#[serde(rename_all = "snake_case")]
#[enumset(serialize_repr = "list")]
pub enum DisplayStatus {
    #[default]
    Normal,
    Hidden,
    Favorite,
}

impl DisplayStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Hidden => "hidden",
            Self::Favorite => "favorite",
        }
    }

    pub fn from_string(string: &str) -> Self {
        match string {
            "normal" => Self::Normal,
            "hidden" => Self::Hidden,
            "favorite" => Self::Favorite,
            _ => Self::Normal,
        }
    }
}

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorldDetails {
    Singleplayer {
        path: String,
        game_mode: SingleplayerGameMode,
        hardcore: bool,
        locked: bool,
    },
    Server {
        index: usize,
        address: String,
        pack_status: ServerPackStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        project_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        content_kind: Option<String>,
    },
}

#[derive(Deserialize, Serialize, Debug, Copy, Clone, Default)]
#[serde(rename_all = "snake_case")]
pub enum SingleplayerGameMode {
    #[default]
    Survival,
    Creative,
    Adventure,
    Spectator,
}

#[derive(Deserialize, Serialize, Debug, Copy, Clone, Default)]
#[serde(rename_all = "snake_case")]
pub enum ServerPackStatus {
    Enabled,
    Disabled,
    #[default]
    Prompt,
}

impl From<Option<bool>> for ServerPackStatus {
    fn from(value: Option<bool>) -> Self {
        match value {
            Some(true) => ServerPackStatus::Enabled,
            Some(false) => ServerPackStatus::Disabled,
            None => ServerPackStatus::Prompt,
        }
    }
}

impl From<ServerPackStatus> for Option<bool> {
    fn from(val: ServerPackStatus) -> Self {
        match val {
            ServerPackStatus::Enabled => Some(true),
            ServerPackStatus::Disabled => Some(false),
            ServerPackStatus::Prompt => None,
        }
    }
}

pub async fn get_recent_worlds(
    limit: usize,
    display_statuses: EnumSet<DisplayStatus>,
) -> Result<Vec<WorldWithInstance>> {
    let state = State::get().await?;
    let instances_dir = state.directories.instances_dir();

    let mut instances = crate::state::list_instances(&state.pool).await?;
    instances.sort_by_key(|x| Reverse(x.instance.last_played));

    let mut result = Vec::with_capacity(limit);

    let mut least_recent_time = None;
    for instance in instances {
        if result.len() >= limit
            && instance.instance.last_played < least_recent_time
        {
            break;
        }
        let instance_id = &instance.instance.id;
        let instance_path = &instance.instance.path;
        let instance_dir = instances_dir.join(instance_path);
        let instance_worlds =
            get_all_worlds_in_instance(instance_id, &instance_dir).await;
        if let Err(e) = instance_worlds {
            tracing::error!(
                "Failed to get worlds for instance {}: {}",
                instance_id,
                e
            );
            continue;
        }
        for world in instance_worlds? {
            let is_older = least_recent_time.is_none()
                || world.last_played < least_recent_time;
            if result.len() >= limit && is_older {
                continue;
            }
            if !display_statuses.contains(world.display_status) {
                continue;
            }
            if is_older {
                least_recent_time = world.last_played;
            }
            result.push(WorldWithInstance {
                instance_id: instance_id.clone(),
                world,
            });
        }
        if result.len() > limit {
            result.sort_by_key(|x| Reverse(x.world.last_played));
            result.truncate(limit);
        }
    }

    if result.len() <= limit {
        result.sort_by_key(|x| Reverse(x.world.last_played));
    }
    Ok(result)
}

pub async fn get_instance_worlds(instance_id: &str) -> Result<Vec<World>> {
    get_all_worlds_in_instance(instance_id, &get_full_path(instance_id).await?)
        .await
}

async fn resolve_instance_id(instance: &str, state: &State) -> Result<String> {
    resolve_instance_identity(instance, state)
        .await
        .map(|(instance_id, _)| instance_id)
}

async fn resolve_instance_identity(
    instance: &str,
    state: &State,
) -> Result<(String, String)> {
    let row = sqlx::query!(
        "
		SELECT id, path
		FROM instances
		WHERE id = ? OR path = ?
		ORDER BY CASE WHEN id = ? THEN 0 ELSE 1 END
		LIMIT 1
		",
        instance,
        instance,
        instance,
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| {
        ErrorKind::InputError(format!(
            "Unknown instance id or path: {instance}"
        ))
        .as_error()
    })?;

    Ok((row.id, row.path))
}

async fn get_all_worlds_in_instance(
    instance_id: &str,
    instance_dir: &Path,
) -> Result<Vec<World>> {
    let mut worlds = vec![];
    get_singleplayer_worlds_in_instance(instance_dir, &mut worlds).await?;
    let state = State::get().await?;

    get_server_worlds_in_instance(instance_id, instance_dir, &mut worlds)
        .await?;

    let attached_data =
        AttachedWorldData::get_all_for_instance(instance_id, &state.pool)
            .await?;
    if !attached_data.is_empty() {
        for world in &mut worlds {
            if let Some(data) = attached_data
                .get(&(world.world_type(), world.world_id().to_owned()))
            {
                attach_world_data_to_world(world, data);
            }
        }
    }

    Ok(worlds)
}

async fn get_singleplayer_worlds_in_instance(
    instance_dir: &Path,
    worlds: &mut Vec<World>,
) -> Result<()> {
    let saves_dir = instance_dir.join("saves");
    if !saves_dir.exists() {
        return Ok(());
    }
    let mut entries = io::read_dir(&saves_dir).await?;
    let mut tasks = JoinSet::new();
    while let Some(world_dir) = entries.next_entry().await? {
        let world_path = world_dir.path();
        if !world_path.join("level.dat").exists() {
            continue;
        }
        tasks.spawn(read_singleplayer_world(world_path));
    }
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Ok(world)) => worlds.push(world),
            Ok(Err(e)) => {
                tracing::warn!("Skipping unreadable world: {e}");
            }
            Err(e) => {
                tracing::warn!("World read task panicked: {e}");
            }
        }
    }

    Ok(())
}

pub async fn get_singleplayer_world(
    instance: &str,
    world: &str,
) -> Result<World> {
    let state = State::get().await?;
    let (instance_id, instance_path) =
        resolve_instance_identity(instance, &state).await?;
    let instance_dir = state.directories.instances_dir().join(instance_path);
    let mut world =
        read_singleplayer_world(get_world_dir(&instance_dir, world)).await?;

    if let Some(data) = AttachedWorldData::get_for_world(
        &instance_id,
        world.world_type(),
        world.world_id(),
        &state.pool,
    )
    .await?
    {
        attach_world_data_to_world(&mut world, &data);
    }
    Ok(world)
}

async fn read_singleplayer_world(world_path: PathBuf) -> Result<World> {
    if let Some(_lock) = try_get_world_session_lock(&world_path).await? {
        read_singleplayer_world_maybe_locked(world_path, false).await
    } else {
        read_singleplayer_world_maybe_locked(world_path, true).await
    }
}

async fn read_singleplayer_world_maybe_locked(
    world_path: PathBuf,
    locked: bool,
) -> Result<World> {
    let raw = io::read(world_path.join("level.dat")).await?;
    let (root, _) = quartz_nbt::io::read_nbt(
        &mut Cursor::new(raw),
        quartz_nbt::io::Flavor::GzCompressed,
    )?;

    let data = root.get::<_, &NbtCompound>("Data").map_err(|_| {
        Error::from(ErrorKind::InputError(
            "Missing Data tag in level.dat".into(),
        ))
    })?;

    let level_name = data
        .get::<_, &str>("LevelName")
        .unwrap_or_default()
        .to_string();
    let last_played = data.get::<_, i64>("LastPlayed").unwrap_or(0);
    let game_type = data.get::<_, i32>("GameType").unwrap_or(0);
    let hardcore = data.get::<_, i8>("hardcore").unwrap_or(0) != 0;

    let icon = if tokio::fs::try_exists(world_path.join("icon.png"))
        .await
        .unwrap_or(false)
    {
        Some(Either::Left(world_path.join("icon.png")))
    } else {
        None
    };

    let game_mode = match game_type {
        0 => SingleplayerGameMode::Survival,
        1 => SingleplayerGameMode::Creative,
        2 => SingleplayerGameMode::Adventure,
        3 => SingleplayerGameMode::Spectator,
        _ => SingleplayerGameMode::Survival,
    };

    Ok(World {
        name: level_name,
        last_played: Utc.timestamp_millis_opt(last_played).single(),
        icon,
        display_status: DisplayStatus::Normal,
        details: WorldDetails::Singleplayer {
            path: world_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string(),
            game_mode,
            hardcore,
            locked,
        },
    })
}

async fn get_server_worlds_in_instance(
    instance_id: &str,
    instance_dir: &Path,
    worlds: &mut Vec<World>,
) -> Result<()> {
    let servers = servers::read(instance_dir).await?;
    if servers.is_empty() {
        return Ok(());
    }

    let state = State::get().await?;
    let join_log = server_join_log::get_joins(instance_id, &state.pool)
        .await
        .ok();

    for (index, server) in servers.into_iter().enumerate() {
        if server.hidden {
            // TODO: Figure out whether we want to hide or show direct connect servers
            continue;
        }
        let world = World {
            name: server.name,
            last_played: join_log
                .as_ref()
                .and_then(|log| {
                    let (host, port) = parse_server_address(&server.ip).ok()?;
                    log.get(&(host.to_owned(), port))
                })
                .copied(),
            icon: server
                .icon
                .and_then(|icon| {
                    Url::parse(&format!("data:image/png;base64,{icon}")).ok()
                })
                .map(Either::Right),
            display_status: DisplayStatus::Normal,
            details: WorldDetails::Server {
                index,
                address: server.ip,
                pack_status: server.accept_textures.into(),
                project_id: None,
                content_kind: None,
            },
        };
        worlds.push(world);
    }
    Ok(())
}

fn attach_world_data_to_world(world: &mut World, data: &AttachedWorldData) {
    world.display_status = data.display_status;
    if let WorldDetails::Server {
        project_id,
        content_kind,
        ..
    } = &mut world.details
    {
        *project_id = data.project_id.clone();
        *content_kind = data.content_kind.clone();
    }
}

pub async fn set_world_display_status(
    instance: &str,
    world_type: WorldType,
    world_id: &str,
    display_status: DisplayStatus,
) -> Result<()> {
    let state = State::get().await?;
    let instance_id = resolve_instance_id(instance, &state).await?;
    attached_world_data::set_display_status(
        &instance_id,
        world_type,
        world_id,
        display_status,
        &state.pool,
    )
    .await?;
    Ok(())
}

pub async fn rename_world(
    instance: &Path,
    world: &str,
    new_name: &str,
) -> Result<()> {
    let world = get_world_dir(instance, world);
    let level_dat_path = world.join("level.dat");
    if !level_dat_path.exists() {
        return Ok(());
    }
    let _lock = get_world_session_lock(&world).await?;

    let level_data = io::read(&level_dat_path).await?;
    let (mut root_data, _) = quartz_nbt::io::read_nbt(
        &mut Cursor::new(level_data),
        quartz_nbt::io::Flavor::GzCompressed,
    )?;
    let data = root_data.get_mut::<_, &mut NbtCompound>("Data")?;

    data.insert(
        "LevelName",
        NbtTag::String(new_name.trim_ascii().to_string()),
    );

    let mut level_data = vec![];
    quartz_nbt::io::write_nbt(
        &mut level_data,
        None,
        &root_data,
        quartz_nbt::io::Flavor::GzCompressed,
    )?;
    io::write(level_dat_path, level_data).await?;
    Ok(())
}

pub async fn reset_world_icon(instance: &Path, world: &str) -> Result<()> {
    let world = get_world_dir(instance, world);
    let icon = world.join("icon.png");
    if let Some(_lock) = try_get_world_session_lock(&world).await? {
        let _ = io::remove_file(icon).await;
    }
    Ok(())
}

pub async fn backup_world(instance: &Path, world: &str) -> Result<u64> {
    validate_world_name(world)?;
    let world_dir = get_world_dir(instance, world);
    let _lock = get_world_session_lock(&world_dir).await?;
    let backups_dir = instance.join("backups");

    io::create_dir_all(&backups_dir).await?;
    let output_path = new_backup_path(&backups_dir, world);
    if let Err(error) = write_world_zip(&world_dir, world, &output_path).await {
        let _ = io::remove_file(&output_path).await;
        return Err(error);
    }
    Ok(io::metadata(output_path).await?.len())
}

pub async fn list_world_backups(instance: &Path) -> Result<Vec<WorldBackup>> {
    let backups_dir = instance.join("backups");
    if !tokio::fs::try_exists(&backups_dir).await? {
        return Ok(vec![]);
    }

    let mut entries = io::read_dir(&backups_dir).await?;
    let mut backups = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let filename = entry.file_name().to_string_lossy().to_string();
        // New and old backups both store the raw world path as the zip's
        // top-level folder. Prefer that over the filename, which has to be
        // sanitized and can collide with the duplicate-name suffix.
        let world = read_backup_world(&entry.path())
            .await
            .ok()
            .flatten()
            .or_else(|| parse_backup_world(&filename));
        let Some(world) = world else {
            continue;
        };
        let metadata = entry.metadata().await?;
        let created_at = metadata
            .modified()
            .ok()
            .map(DateTime::<Utc>::from)
            .unwrap_or_else(|| DateTime::<Utc>::from(std::time::UNIX_EPOCH));
        backups.push(WorldBackup {
            filename,
            world,
            created_at,
            size: metadata.len(),
        });
    }

    backups.sort_by_key(|backup| Reverse(backup.created_at));
    Ok(backups)
}

pub async fn restore_world_backup(
    instance: &Path,
    world: &str,
    backup_filename: &str,
) -> Result<()> {
    validate_world_name(world)?;
    let backups_dir = instance.join("backups");
    let backup_path = backup_path(&backups_dir, backup_filename)?;
    if !tokio::fs::try_exists(&backup_path).await? {
        return Err(ErrorKind::InputError(format!(
            "Backup not found: {backup_filename}"
        ))
        .into());
    }

    let world_dir = get_world_dir(instance, world);
    if !tokio::fs::try_exists(&world_dir).await? {
        return Err(
            ErrorKind::InputError(format!("World not found: {world}")).into()
        );
    }

    let backup_world = read_backup_world(&backup_path).await?;
    if backup_world.as_deref() != Some(world) {
        return Err(ErrorKind::InputError(format!(
            "Backup does not belong to world: {world}"
        ))
        .into());
    }

    let _lock = get_world_session_lock(&world_dir).await?;

    // Keep the state we are about to replace. If extraction fails, the user
    // still has this archive to fall back to.
    io::create_dir_all(&backups_dir).await?;
    let preserve_path = new_backup_path(&backups_dir, world);
    if let Err(error) = write_world_zip(&world_dir, world, &preserve_path).await
    {
        let _ = io::remove_file(&preserve_path).await;
        return Err(error);
    }

    // Keep staging outside saves/ so a world refresh cannot see it as a world.
    let temp_dir = instance.join(format!(".restore-{}", uuid::Uuid::new_v4()));
    io::create_dir_all(&temp_dir).await?;

    if let Err(error) = extract_world_backup(&backup_path, &temp_dir).await {
        let _ = io::remove_dir_all(&temp_dir).await;
        return Err(error);
    }

    let result = replace_world_contents(&world_dir, &temp_dir).await;
    let _ = io::remove_dir_all(&temp_dir).await;
    result?;

    Ok(())
}

fn new_backup_path(backups_dir: &Path, world: &str) -> PathBuf {
    let name_base = {
        let now = Local::now();
        let formatted_time = now.format("%Y-%m-%d_%H-%M-%S");
        format!("{formatted_time}_{world}")
    };
    backups_dir.join(find_available_name(backups_dir, &name_base, ".zip"))
}

async fn write_world_zip(
    world_dir: &Path,
    world: &str,
    output_path: &Path,
) -> Result<()> {
    let writer = tokio::fs::File::create(output_path).await?;
    let mut writer = async_zip::tokio::write::ZipFileWriter::with_tokio(writer);

    let mut walker = WalkDir::new(world_dir);
    while let Some(entry) = walker.next().await {
        let entry = entry.map_err(|e| io::IOError::IOPathError {
            path: e.path().unwrap().to_string_lossy().to_string(),
            source: e.into_io().unwrap(),
        })?;
        if !entry.file_type().await?.is_file() {
            continue;
        }
        if entry.file_name() == "session.lock" {
            continue;
        }
        let zip_filename = format!(
            "{world}/{}",
            entry
                .path()
                .strip_prefix(world_dir)?
                .display()
                .to_string()
                .replace('\\', "/")
        );
        let mut stream = writer
            .write_entry_stream(
                ZipEntryBuilder::new(zip_filename.into(), Compression::Deflate)
                    .build(),
            )
            .await?
            .compat_write();
        let mut source = tokio::fs::File::open(entry.path()).await?;
        tokio::io::copy(&mut source, &mut stream).await?;
        stream.into_inner().close().await?;
    }

    writer.close().await?;
    Ok(())
}

async fn read_backup_world(path: &Path) -> Result<Option<String>> {
    let reader = async_zip::tokio::read::fs::ZipFileReader::new(path).await?;
    for entry in reader.file().entries() {
        let Ok(filename) = entry.filename().as_str() else {
            continue;
        };
        let Some(world) = filename.split('/').next() else {
            continue;
        };
        if !world.is_empty() && world != "." && world != ".." {
            return Ok(Some(world.to_string()));
        }
    }
    Ok(None)
}

fn validate_world_name(world: &str) -> Result<()> {
    let path = Path::new(world);
    let valid = !world.is_empty()
        && world != "."
        && world != ".."
        && !world.contains(['/', '\\', '\0'])
        && path.components().count() == 1
        && matches!(path.components().next(), Some(Component::Normal(_)));
    if valid {
        Ok(())
    } else {
        Err(
            ErrorKind::InputError(format!("Invalid world name: {world}"))
                .into(),
        )
    }
}

fn parse_backup_world(filename: &str) -> Option<String> {
    let stem = filename.strip_suffix(".zip")?;
    let mut parts = stem.splitn(3, '_');
    let date = parts.next()?;
    let time = parts.next()?;
    let world = parts.next()?;
    if date.len() != 10 || time.len() != 8 || world.is_empty() {
        return None;
    }

    Some(strip_copy_suffix(world).to_string())
}

fn strip_copy_suffix(world: &str) -> &str {
    let Some(index) = world.rfind(" (") else {
        return world;
    };
    if !world.ends_with(')')
        || !world[index + 2..world.len() - 1]
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        return world;
    }
    &world[..index]
}

fn backup_path(backups_dir: &Path, filename: &str) -> Result<PathBuf> {
    let is_single_normal_component = Path::new(filename)
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
        && Path::new(filename).components().count() == 1;
    if !is_single_normal_component
        || filename.contains(['/', '\\'])
        || filename == "."
        || filename == ".."
        || !filename.to_ascii_lowercase().ends_with(".zip")
    {
        return Err(ErrorKind::InputError(format!(
            "Invalid backup filename: {filename}"
        ))
        .into());
    }

    Ok(backups_dir.join(filename))
}

fn backup_entry_relative_path(filename: &str) -> Result<Option<PathBuf>> {
    if filename.is_empty() || filename.contains('\\') {
        return Err(ErrorKind::InputError(format!(
            "Invalid path in backup: {filename}"
        ))
        .into());
    }
    if filename.ends_with('/') {
        return Ok(None);
    }

    let mut parts = filename.split('/');
    let prefix = parts.next().unwrap_or_default();
    if prefix.is_empty() || prefix == "." || prefix == ".." {
        return Err(ErrorKind::InputError(format!(
            "Invalid path in backup: {filename}"
        ))
        .into());
    }
    let relative = parts.collect::<Vec<_>>().join("/");
    if relative.is_empty() {
        return Ok(None);
    }
    if relative.contains(':') {
        return Err(ErrorKind::InputError(format!(
            "Invalid path in backup: {filename}"
        ))
        .into());
    }

    let relative_path = Path::new(&relative);
    if relative_path.is_absolute()
        || relative_path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(ErrorKind::InputError(format!(
            "Invalid path in backup: {filename}"
        ))
        .into());
    }
    if relative_path.file_name().and_then(|name| name.to_str())
        == Some("session.lock")
    {
        return Ok(None);
    }

    Ok(Some(relative_path.to_path_buf()))
}

async fn extract_world_backup(backup: &Path, temp_dir: &Path) -> Result<usize> {
    let reader = async_zip::tokio::read::fs::ZipFileReader::new(backup).await?;
    let entry_count = reader.file().entries().len();
    let mut extracted = 0;

    for index in 0..entry_count {
        let filename = reader.file().entries()[index]
            .filename()
            .as_str()?
            .to_owned();
        let Some(relative_path) = backup_entry_relative_path(&filename)? else {
            continue;
        };

        let destination = temp_dir.join(relative_path);
        if let Some(parent) = destination.parent() {
            io::create_dir_all(parent).await?;
        }
        let mut destination_file =
            tokio::fs::File::create(&destination).await?;
        let mut entry_reader = reader.reader_with_entry(index).await?.compat();
        tokio::io::copy(&mut entry_reader, &mut destination_file).await?;
        destination_file.flush().await?;
        extracted += 1;
    }

    if extracted == 0 {
        return Err(ErrorKind::InputError(
            "Backup contains no world files".into(),
        )
        .into());
    }

    Ok(extracted)
}

async fn replace_world_contents(
    world_dir: &Path,
    source_dir: &Path,
) -> Result<()> {
    let mut entries = io::read_dir(world_dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.file_name().and_then(|name| name.to_str())
            == Some("session.lock")
        {
            continue;
        }
        if entry.file_type().await?.is_dir() {
            io::remove_dir_all(&path).await?;
        } else {
            io::remove_file(&path).await?;
        }
    }

    let mut walker = WalkDir::new(source_dir);
    while let Some(entry) = walker.next().await {
        let entry = entry.map_err(|e| io::IOError::IOPathError {
            path: e.path().unwrap().to_string_lossy().to_string(),
            source: e.into_io().unwrap(),
        })?;
        if !entry.file_type().await?.is_file() {
            continue;
        }
        let entry_path = entry.path();
        let relative_path = entry_path.strip_prefix(source_dir)?;
        let destination = world_dir.join(relative_path);
        if let Some(parent) = destination.parent() {
            io::create_dir_all(parent).await?;
        }
        let mut source = tokio::fs::File::open(&entry_path).await?;
        let mut destination_file =
            tokio::fs::File::create(&destination).await?;
        tokio::io::copy(&mut source, &mut destination_file).await?;
        destination_file.flush().await?;
    }

    Ok(())
}

fn find_available_name(dir: &Path, file_name: &str, extension: &str) -> String {
    static RESERVED_WINDOWS_FILENAMES: LazyLock<Regex> = LazyLock::new(|| {
        RegexBuilder::new(r#"^.*\.|(?:COM|CLOCK\$|CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\..*)?$"#)
            .case_insensitive(true)
            .build()
            .unwrap()
    });
    static COPY_COUNTER_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        RegexBuilder::new(r#"^(?<name>.*) \((?<count>\d*)\)$"#)
            .case_insensitive(true)
            .unicode(true)
            .build()
            .unwrap()
    });

    let mut file_name = file_name.replace(
        [
            '/', '\n', '\r', '\t', '\0', '\x0c', '`', '?', '*', '\\', '<', '>',
            '|', '"', ':', '.', '/', '"',
        ],
        "_",
    );
    if RESERVED_WINDOWS_FILENAMES.is_match(&file_name) {
        file_name.insert(0, '_');
        file_name.push('_');
    }

    let mut count = 0;
    if let Some(find) = COPY_COUNTER_PATTERN.captures(&file_name) {
        count = find
            .name("count")
            .unwrap()
            .as_str()
            .parse::<i32>()
            .unwrap_or(0);
        let end = find.name("name").unwrap().end();
        drop(find);
        file_name.truncate(end);
    }

    if file_name.len() > 255 - extension.len() {
        file_name.truncate(255 - extension.len());
    }

    let mut current_attempt = file_name.clone();
    loop {
        if count != 0 {
            let with_count = format!(" ({count})");
            if file_name.len() > 255 - with_count.len() {
                current_attempt.truncate(255 - with_count.len());
            }
            current_attempt.push_str(&with_count);
        }

        current_attempt.push_str(extension);

        let result = dir.join(&current_attempt);
        if !result.exists() {
            return current_attempt;
        }

        count += 1;
        current_attempt.replace_range(..current_attempt.len(), &file_name);
    }
}

pub async fn delete_world(instance: &Path, world: &str) -> Result<()> {
    let world = get_world_dir(instance, world);
    let lock = get_world_session_lock(&world).await?;
    let lock_path = world.join("session.lock");

    let mut dir = io::read_dir(&world).await?;
    while let Some(entry) = dir.next_entry().await? {
        let path = entry.path();
        if entry.file_type().await?.is_dir() {
            io::remove_dir_all(path).await?;
            continue;
        }
        if path != lock_path {
            io::remove_file(path).await?;
        }
    }

    drop(lock);
    io::remove_file(lock_path).await?;
    io::remove_dir(world).await?;

    Ok(())
}

fn get_world_dir(instance: &Path, world: &str) -> PathBuf {
    instance.join("saves").join(world)
}

async fn get_world_session_lock(world: &Path) -> Result<tokio::fs::File> {
    let lock_path = world.join("session.lock");
    let mut file = tokio::fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .await?;
    file.write_all("☃".as_bytes()).await?;
    file.sync_all().await?;
    let locked = file.try_lock_exclusive()?;
    locked.then_some(file).ok_or_else(|| {
        io::IOError::IOPathError {
            source: std::io::Error::new(
                std::io::ErrorKind::ResourceBusy,
                "already locked by Minecraft",
            ),
            path: lock_path.to_string_lossy().into_owned(),
        }
        .into()
    })
}

async fn try_get_world_session_lock(
    world: &Path,
) -> Result<Option<tokio::fs::File>> {
    let file = tokio::fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(world.join("session.lock"))
        .await?;
    file.sync_all().await?;
    let locked = file.try_lock_exclusive()?;
    Ok(locked.then_some(file))
}

pub async fn add_server_to_instance(
    instance_id: &str,
    name: String,
    address: String,
    pack_status: ServerPackStatus,
    project_id: Option<String>,
    content_kind: Option<String>,
) -> Result<usize> {
    let state = State::get().await?;
    let (instance_id, instance_path) =
        resolve_instance_identity(instance_id, &state).await?;
    let instance_dir = state.directories.instances_dir().join(instance_path);
    let mut servers = servers::read(&instance_dir).await?;
    let insert_index = servers
        .iter()
        .position(|x| x.hidden)
        .unwrap_or(servers.len());
    servers.insert(
        insert_index,
        servers::ServerData {
            name,
            ip: address.clone(),
            accept_textures: pack_status.into(),
            hidden: false,
            icon: None,
        },
    );
    servers::write(&instance_dir, &servers).await?;

    if project_id.is_some() || content_kind.is_some() {
        if let Some(project_id) = &project_id {
            attached_world_data::set_project_id(
                &instance_id,
                WorldType::Server,
                &address,
                project_id,
                &state.pool,
            )
            .await?;
        }
        if let Some(content_kind) = &content_kind {
            attached_world_data::set_content_kind(
                &instance_id,
                WorldType::Server,
                &address,
                content_kind,
                &state.pool,
            )
            .await?;
        }
    }

    Ok(insert_index)
}

pub async fn edit_server_in_instance(
    instance_id: &str,
    index: usize,
    name: String,
    address: String,
    pack_status: ServerPackStatus,
) -> Result<()> {
    let state = State::get().await?;
    let (_, instance_path) =
        resolve_instance_identity(instance_id, &state).await?;
    let instance_dir = state.directories.instances_dir().join(instance_path);
    let mut servers = servers::read(&instance_dir).await?;
    let server =
        servers
            .get_mut(index)
            .filter(|x| !x.hidden)
            .ok_or_else(|| {
                ErrorKind::InputError(format!(
                    "No editable server at index {index}"
                ))
                .as_error()
            })?;
    server.name = name;
    server.ip = address;
    server.accept_textures = pack_status.into();
    servers::write(&instance_dir, &servers).await?;
    Ok(())
}

pub async fn remove_server_from_instance(
    instance_id: &str,
    index: usize,
) -> Result<()> {
    let state = State::get().await?;
    let (_, instance_path) =
        resolve_instance_identity(instance_id, &state).await?;
    let instance_dir = state.directories.instances_dir().join(instance_path);
    let mut servers = servers::read(&instance_dir).await?;
    if servers.get(index).as_ref().is_none_or(|x| x.hidden) {
        return Err(ErrorKind::InputError(format!(
            "No removable server at index {index}"
        ))
        .into());
    }
    servers.remove(index);
    servers::write(&instance_dir, &servers).await?;
    Ok(())
}

pub mod servers {
    use crate::Result;
    use crate::util::io;
    use serde::{Deserialize, Serialize};
    use std::path::Path;

    #[derive(Serialize, Deserialize, Debug, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct ServerData {
        #[serde(default)]
        pub hidden: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub icon: Option<String>,
        #[serde(default)]
        pub ip: String,
        #[serde(default)]
        pub name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub accept_textures: Option<bool>,
    }

    pub async fn read(instance_dir: &Path) -> Result<Vec<ServerData>> {
        #[derive(Deserialize, Debug)]
        struct ServersData {
            #[serde(default)]
            servers: Vec<ServerData>,
        }

        let servers_dat_path = instance_dir.join("servers.dat");
        if !servers_dat_path.exists() {
            return Ok(vec![]);
        }
        let servers_data = io::read(servers_dat_path).await?;
        let servers_data: ServersData = quartz_nbt::serde::deserialize(
            &servers_data,
            quartz_nbt::io::Flavor::Uncompressed,
        )?
        .0;
        Ok(servers_data.servers)
    }

    pub async fn write(
        instance_dir: &Path,
        servers: &[ServerData],
    ) -> Result<()> {
        #[derive(Serialize, Debug)]
        struct ServersData<'a> {
            servers: &'a [ServerData],
        }

        let servers_dat_path = instance_dir.join("servers.dat");
        let data = quartz_nbt::serde::serialize(
            &ServersData { servers },
            None,
            quartz_nbt::io::Flavor::Uncompressed,
        )?;
        io::write(servers_dat_path, data).await?;
        Ok(())
    }

    pub async fn write_default(instance_dir: &Path) -> Result<()> {
        write_default_with_name(instance_dir, None).await
    }

    /// Writes the bundled Ayin server entry, optionally appending the
    /// installed modpack's name to the display name (e.g. "Ayin's Server
    /// RLCraft") so players can tell which pack a server entry belongs to.
    pub async fn write_default_with_name(
        instance_dir: &Path,
        modpack_name: Option<&str>,
    ) -> Result<()> {
        let name = match modpack_name.map(str::trim) {
            Some(suffix) if !suffix.is_empty() => {
                format!("Ayin's Server {suffix}")
            }
            _ => "Ayin's Server".to_string(),
        };
        let default_server = ServerData {
            hidden: false,
            icon: None,
            ip: "ayinaki.duckdns.org:25565".to_string(),
            name,
            accept_textures: Some(true),
        };
        write(instance_dir, &[default_server]).await
    }
}

pub async fn get_instance_protocol_version(
    instance_id: &str,
) -> Result<Option<ProtocolVersion>> {
    let metadata =
        crate::api::instance::get(instance_id)
            .await?
            .ok_or_else(|| {
                ErrorKind::InputError(format!(
                    "Could not find instance {instance_id}"
                ))
            })?;
    if metadata.instance.install_stage != InstanceInstallStage::Installed {
        return Ok(None);
    }

    if let Some(protocol_version) =
        metadata.applied_content_set.protocol_version
    {
        return Ok(Some(ProtocolVersion::modern(protocol_version)));
    }
    if let Some(protocol_version) =
        OLD_PROTOCOL_VERSIONS.get(&metadata.applied_content_set.game_version)
    {
        return Ok(Some(*protocol_version));
    }

    let state = State::get().await?;
    let (minecraft, version_index) =
        crate::launcher::resolve_minecraft_manifest(
            &metadata.applied_content_set.game_version,
            &state,
        )
        .await?;
    let version = &minecraft.versions[version_index];

    let loader_version = get_loader_version_from_profile(
        &metadata.applied_content_set.game_version,
        metadata.applied_content_set.loader,
        metadata.applied_content_set.loader_version.as_deref(),
    )
    .await?;
    if metadata.applied_content_set.loader != ModLoader::Vanilla
        && loader_version.is_none()
    {
        return Ok(None);
    }

    let version_jar =
        loader_version.as_ref().map_or(version.id.clone(), |it| {
            format!("{}-{}", version.id.clone(), it.id.clone())
        });

    let state = State::get().await?;
    let client_path = state
        .directories
        .version_dir(&version_jar)
        .join(format!("{version_jar}.jar"));

    if !client_path.exists() {
        return Ok(None);
    }

    let version = launcher::read_protocol_version_from_jar(client_path).await?;
    if version.is_some() {
        crate::state::instances::commands::set_applied_content_set_protocol_version(
            &metadata.instance.id,
            version,
            &state.pool,
        )
        .await?;
    }
    Ok(version.map(ProtocolVersion::modern))
}

pub async fn get_server_status(
    address: &str,
    protocol_version: Option<ProtocolVersion>,
) -> Result<ServerStatus> {
    tracing::debug!(
        "Pinging {address} with protocol version {protocol_version:?}"
    );

    get_server_status_old(address, protocol_version).await
    // get_server_status_new(address, protocol_version).await
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn parses_backup_world_names() {
        assert_eq!(
            parse_backup_world("2026-12-04_21-30-00_My_World.zip").as_deref(),
            Some("My_World")
        );
        assert_eq!(
            parse_backup_world("2026-12-04_21-30-00_My World (1).zip")
                .as_deref(),
            Some("My World")
        );
        assert_eq!(parse_backup_world("not-a-backup.zip"), None);
    }

    #[test]
    fn rejects_unsafe_backup_paths() {
        let backups = Path::new("/tmp/backups");
        assert!(backup_path(backups, "../escape.zip").is_err());
        assert!(backup_path(backups, "nested/backup.zip").is_err());
        assert!(backup_path(backups, "nested\\backup.zip").is_err());
        assert!(backup_path(backups, "backup.txt").is_err());

        assert!(backup_entry_relative_path("world/../escape.dat").is_err());
        assert!(backup_entry_relative_path("world\\escape.dat").is_err());
        assert_eq!(
            backup_entry_relative_path("world/level.dat")
                .unwrap()
                .unwrap(),
            PathBuf::from("level.dat")
        );
        assert!(
            backup_entry_relative_path("world/session.lock")
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn preserves_world_identity_for_sanitized_names() {
        let instance = std::env::temp_dir()
            .join(format!("ayin-backup-names-{}", uuid::Uuid::new_v4()));
        for world in ["My.World", "World (1)"] {
            let world_dir = instance.join("saves").join(world);
            tokio::fs::create_dir_all(&world_dir).await.unwrap();
            tokio::fs::write(world_dir.join("level.dat"), world.as_bytes())
                .await
                .unwrap();
            backup_world(&instance, world).await.unwrap();
        }

        let backups = list_world_backups(&instance).await.unwrap();
        let dotted = backups
            .iter()
            .find(|backup| backup.world == "My.World")
            .expect("dotted world backup should keep its identity");
        let duplicate_style = backups
            .iter()
            .find(|backup| backup.world == "World (1)")
            .expect("parenthesized world backup should keep its identity");

        tokio::fs::write(
            instance.join("saves").join("My.World").join("level.dat"),
            b"changed",
        )
        .await
        .unwrap();
        restore_world_backup(&instance, "My.World", &dotted.filename)
            .await
            .unwrap();
        assert_eq!(
            tokio::fs::read(
                instance.join("saves").join("My.World").join("level.dat")
            )
            .await
            .unwrap(),
            b"My.World"
        );

        restore_world_backup(&instance, "World (1)", &duplicate_style.filename)
            .await
            .unwrap();

        let _ = tokio::fs::remove_dir_all(&instance).await;
    }

    #[tokio::test]
    async fn rejects_backups_for_another_world() {
        let instance = std::env::temp_dir()
            .join(format!("ayin-backup-mismatch-{}", uuid::Uuid::new_v4()));
        for world in ["Source", "Target"] {
            let world_dir = instance.join("saves").join(world);
            tokio::fs::create_dir_all(&world_dir).await.unwrap();
            tokio::fs::write(world_dir.join("level.dat"), world.as_bytes())
                .await
                .unwrap();
        }

        backup_world(&instance, "Source").await.unwrap();
        let backups = list_world_backups(&instance).await.unwrap();
        let result =
            restore_world_backup(&instance, "Target", &backups[0].filename)
                .await;
        assert!(result.is_err());
        assert_eq!(
            tokio::fs::read(
                instance.join("saves").join("Target").join("level.dat")
            )
            .await
            .unwrap(),
            b"Target"
        );
        assert!(
            restore_world_backup(&instance, "../escape", &backups[0].filename)
                .await
                .is_err()
        );

        let _ = tokio::fs::remove_dir_all(&instance).await;
    }

    #[tokio::test]
    async fn backs_up_and_restores_a_world() {
        let instance = std::env::temp_dir()
            .join(format!("ayin-backup-test-{}", uuid::Uuid::new_v4()));
        let world_dir = instance.join("saves").join("TestWorld");
        tokio::fs::create_dir_all(&world_dir).await.unwrap();
        tokio::fs::write(world_dir.join("level.dat"), b"original")
            .await
            .unwrap();

        let size = backup_world(&instance, "TestWorld").await.unwrap();
        assert!(size > 0);

        let backups = list_world_backups(&instance).await.unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(backups[0].world, "TestWorld");

        tokio::fs::write(world_dir.join("level.dat"), b"changed")
            .await
            .unwrap();
        restore_world_backup(&instance, "TestWorld", &backups[0].filename)
            .await
            .unwrap();
        assert_eq!(
            tokio::fs::read(world_dir.join("level.dat")).await.unwrap(),
            b"original"
        );

        let after_restore = list_world_backups(&instance).await.unwrap();
        assert!(after_restore.len() >= 2);

        let _ = tokio::fs::remove_dir_all(&instance).await;
    }
}

async fn get_server_status_old(
    address: &str,
    protocol_version: Option<ProtocolVersion>,
) -> Result<ServerStatus> {
    let (original_host, original_port) = parse_server_address(address)?;
    let (host, port) =
        resolve_server_address(original_host, original_port).await?;
    tracing::debug!(
        "Pinging {address} with protocol version {protocol_version:?}"
    );
    server_ping::get_server_status(
        &(&host as &str, port),
        (original_host, original_port),
        protocol_version,
    )
    .await
}

async fn _get_server_status_new(
    address: &str,
    protocol_version: Option<ProtocolVersion>,
) -> Result<ServerStatus> {
    let (address, port) = match address.rsplit_once(':') {
        Some((addr, port)) => {
            let port = port.parse::<u16>().map_err(|_err| {
                Error::from(ErrorKind::InputError("invalid port number".into()))
            })?;
            (addr, port)
        }
        None => (address, 25565),
    };

    let mut builder = async_minecraft_ping::ConnectionConfig::build(address)
        .with_port(port)
        .with_srv_lookup();

    if let Some(version) = protocol_version {
        builder = builder.with_protocol_version(version.version as usize)
    }

    let conn = builder.connect().await.map_err(|_err| {
        Error::from(ErrorKind::InputError("failed to connect to server".into()))
    })?;

    let ping_conn = conn.status().await.map_err(|_err| {
        Error::from(ErrorKind::InputError("failed to get server status".into()))
    })?;
    let status = &ping_conn.status;
    let description = match &status.description {
        ServerDescription::Plain(text) => {
            serde_json::value::to_raw_value(&text).ok()
        }
        ServerDescription::Object { text } => {
            // TODO: `text` always seems to be empty?
            RawValue::from_string(text.clone()).ok()
        }
    };

    let players = ServerPlayers {
        max: status.players.max,
        online: status.players.online,
        sample: status
            .players
            .sample
            .as_ref()
            .map(|sample| {
                sample
                    .iter()
                    .map(|player| ServerGameProfile {
                        id: player.id.clone(),
                        name: player.name.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    let version = ServerVersion {
        name: status.version.name.clone(),
        protocol: status.version.protocol,
        legacy: false,
    };
    let favicon = status.favicon.as_ref().and_then(|url| url.parse().ok());

    let latency = {
        let start = Instant::now();
        let ping_magic = Utc::now().timestamp_millis().cast_unsigned();
        ping_conn.ping(ping_magic).await.map_err(|_err| {
            Error::from(ErrorKind::InputError("failed to do ping".into()))
        })?;
        start.elapsed().as_millis() as i64
    };

    Ok(ServerStatus {
        description,
        players: Some(players),
        version: Some(version),
        favicon,
        enforces_secure_chat: false,
        ping: Some(latency),
    })
}
