import { get_project_v3 } from '@/helpers/cache.js'
import { install_existing_instance, wait_for_install_job } from '@/helpers/install'
import { edit, update_managed_modrinth_version } from '@/helpers/instance'
import { get_by_instance_id } from '@/helpers/process'
import type { GameInstance } from '@/helpers/types'
import { getServerAddress } from '@/helpers/worlds'

export type LinkedServerTarget = {
	address: string | null
	kind: 'vanilla' | 'modpack' | null
	versionId: string | null
	gameVersion: string | null
}

export type ServerVersionMismatch = {
	kind: 'vanilla' | 'modpack'
	installed: string
	server: string
}

export async function getLinkedServerTarget(
	instance: Pick<GameInstance, 'link'>,
): Promise<LinkedServerTarget | null> {
	const link = instance.link
	if (!link) return null
	if (link.type !== 'server_project' && link.type !== 'server_project_modpack') return null

	const projectId =
		link.type === 'server_project_modpack'
			? (link.server_project_id ?? link.project_id)
			: link.project_id
	if (projectId == null) return null

	const id = String(projectId).trim()
	// CurseForge links use numeric ids and are not Modrinth projects.
	if (!id || !Number.isNaN(Number(id))) return null

	try {
		const project = await get_project_v3(id)
		const javaServer = project?.minecraft_java_server
		const content = javaServer?.content
		return {
			address: getServerAddress(javaServer),
			kind: content?.kind ?? null,
			versionId: content?.kind === 'modpack' ? content.version_id : null,
			gameVersion: content?.kind === 'vanilla' ? (content.recommended_game_version ?? null) : null,
		}
	} catch {
		return null
	}
}

function getInstalledModpackVersion(instance: GameInstance): string | null {
	const link = instance.link
	if (link?.type === 'server_project_modpack') return link.content_version_id
	if (link?.type === 'modrinth_modpack') return link.version_id
	return null
}

export function getServerVersionMismatch(
	instance: GameInstance,
	target: LinkedServerTarget,
): ServerVersionMismatch | null {
	if (
		target.kind === 'vanilla' &&
		target.gameVersion &&
		instance.game_version !== target.gameVersion
	) {
		return { kind: 'vanilla', installed: instance.game_version, server: target.gameVersion }
	}

	if (target.kind === 'modpack' && target.versionId) {
		const installed = getInstalledModpackVersion(instance)
		if (installed !== target.versionId) {
			return { kind: 'modpack', installed: installed ?? '', server: target.versionId }
		}
	}

	return null
}

export class RunningInstanceError extends Error {}

export async function updateInstanceToServerVersion(
	instance: GameInstance,
	target: LinkedServerTarget,
) {
	let running: unknown
	try {
		running = await get_by_instance_id(instance.id)
	} catch {
		throw new RunningInstanceError()
	}
	if (!Array.isArray(running) || running.length > 0) throw new RunningInstanceError()

	if (target.kind === 'vanilla' && target.gameVersion) {
		if (instance.game_version === target.gameVersion) return

		const previousGameVersion = instance.game_version
		await edit(instance.id, { game_version: target.gameVersion })
		try {
			const job = await install_existing_instance(instance.id, false)
			await wait_for_install_job(job.job_id)
		} catch (error) {
			await edit(instance.id, { game_version: previousGameVersion }).catch(() => {})
			throw error
		}
		return
	}

	if (target.kind === 'modpack' && target.versionId) {
		if (getInstalledModpackVersion(instance) === target.versionId) return
		const job = await update_managed_modrinth_version(instance.id, target.versionId)
		await wait_for_install_job(job.job_id)
	}
}
