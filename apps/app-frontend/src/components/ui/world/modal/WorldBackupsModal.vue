<template>
	<NewModal
		ref="modal"
		:header="formatMessage(messages.title)"
		max-width="640px"
		:on-hide="resetPendingRestore"
	>
		<div v-if="world" class="flex flex-col gap-4">
			<div class="flex flex-wrap items-center justify-between gap-3">
				<div>
					<p class="m-0 font-semibold text-contrast">{{ world.name }}</p>
					<p class="m-0 text-sm text-secondary">
						{{ formatMessage(messages.description) }}
					</p>
				</div>
				<ButtonStyled color="brand">
					<button :disabled="busy || world.locked" @click="backupNow">
						<DownloadIcon aria-hidden="true" />
						{{ formatMessage(messages.backupNow) }}
					</button>
				</ButtonStyled>
			</div>

			<Admonition v-if="world.locked" type="critical">
				{{ formatMessage(messages.worldLocked) }}
			</Admonition>

			<div v-if="loading" class="flex items-center gap-2 text-secondary">
				<SpinnerIcon class="animate-spin" aria-hidden="true" />
				{{ formatMessage(messages.loading) }}
			</div>

			<p v-else-if="backups.length === 0" class="m-0 text-secondary">
				{{ formatMessage(messages.empty) }}
			</p>

			<div v-else class="flex flex-col gap-2">
				<div
					v-for="backup in backups"
					:key="backup.filename"
					class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-solid border-surface-5 bg-surface-3 p-3"
				>
					<div class="min-w-0">
						<p class="m-0 font-semibold text-contrast">
							{{ formatDateTime(backup.created_at) }}
						</p>
						<p class="m-0 truncate text-sm text-secondary">
							{{ backup.filename }}
						</p>
						<p class="m-0 text-xs text-secondary">
							{{ formatBytes(backup.size) }}
						</p>
					</div>
					<ButtonStyled type="outlined">
						<button :disabled="busy || world.locked" @click="askRestore(backup)">
							<UpdatedIcon aria-hidden="true" />
							{{ formatMessage(messages.restore) }}
						</button>
					</ButtonStyled>
				</div>
			</div>

			<Admonition
				v-if="pendingRestore"
				type="critical"
				:header="formatMessage(messages.confirmTitle, { name: world.name })"
			>
				{{ formatMessage(messages.confirmBody) }}
			</Admonition>

			<div v-if="pendingRestore" class="flex flex-wrap justify-end gap-2">
				<ButtonStyled type="outlined">
					<button @click="resetPendingRestore">
						{{ formatMessage(messages.cancel) }}
					</button>
				</ButtonStyled>
				<ButtonStyled color="red">
					<button :disabled="busy || world.locked" @click="confirmRestore">
						<SpinnerIcon v-if="restoring" class="animate-spin" aria-hidden="true" />
						<UpdatedIcon v-else aria-hidden="true" />
						{{ formatMessage(messages.restore) }}
					</button>
				</ButtonStyled>
			</div>
		</div>

		<template #actions>
			<div class="flex justify-end">
				<ButtonStyled type="outlined">
					<button @click="hide">{{ formatMessage(messages.close) }}</button>
				</ButtonStyled>
			</div>
		</template>
	</NewModal>
</template>

<script setup lang="ts">
import { DownloadIcon, SpinnerIcon, UpdatedIcon } from '@modrinth/assets'
import {
	Admonition,
	ButtonStyled,
	defineMessages,
	injectNotificationManager,
	NewModal,
	useFormatBytes,
	useFormatDateTime,
	useVIntl,
} from '@modrinth/ui'
import { computed, nextTick, ref } from 'vue'

import type { GameInstance } from '@/helpers/types'
import {
	backup_world,
	list_world_backups,
	restore_world_backup,
	type SingleplayerWorld,
	type WorldBackup,
} from '@/helpers/worlds.ts'

const props = defineProps<{
	instance: GameInstance
	world: SingleplayerWorld | null
}>()

const emit = defineEmits<{
	(e: 'changed'): void
}>()

const { formatMessage } = useVIntl()
const { addNotification, handleError } = injectNotificationManager()
const formatDateTime = useFormatDateTime({
	timeStyle: 'short',
	dateStyle: 'medium',
})
const formatBytes = useFormatBytes()

const messages = defineMessages({
	title: {
		id: 'app.instance.worlds.backups.title',
		defaultMessage: 'World backups',
	},
	description: {
		id: 'app.instance.worlds.backups.description',
		defaultMessage: 'Create a backup before a risky change, or restore an earlier copy.',
	},
	backupNow: {
		id: 'app.instance.worlds.backups.backup-now',
		defaultMessage: 'Back up now',
	},
	loading: {
		id: 'app.instance.worlds.backups.loading',
		defaultMessage: 'Loading backups...',
	},
	empty: {
		id: 'app.instance.worlds.backups.empty',
		defaultMessage: 'No backups for this world yet.',
	},
	restore: {
		id: 'app.instance.worlds.backups.restore',
		defaultMessage: 'Restore',
	},
	confirmTitle: {
		id: 'app.instance.worlds.backups.confirm-title',
		defaultMessage: 'Restore {name}?',
	},
	confirmBody: {
		id: 'app.instance.worlds.backups.confirm-body',
		defaultMessage:
			'The current world is saved as a new backup before this copy is restored. The game must be closed first.',
	},
	worldLocked: {
		id: 'app.instance.worlds.backups.world-locked',
		defaultMessage:
			'This world is open in Minecraft. Close the game before backing up or restoring it.',
	},
	backupCreated: {
		id: 'app.instance.worlds.backups.created',
		defaultMessage: 'World backup created',
	},
	restored: {
		id: 'app.instance.worlds.backups.restored',
		defaultMessage: 'World backup restored',
	},
	close: {
		id: 'app.instance.worlds.backups.close',
		defaultMessage: 'Close',
	},
	cancel: {
		id: 'app.instance.worlds.backups.cancel',
		defaultMessage: 'Cancel',
	},
})

const modal = ref<InstanceType<typeof NewModal>>()
const loading = ref(false)
const backingUp = ref(false)
const restoring = ref(false)
const backups = ref<WorldBackup[]>([])
const pendingRestore = ref<WorldBackup | null>(null)
const busy = computed(() => backingUp.value || restoring.value)

async function load() {
	if (!props.world) return
	loading.value = true
	try {
		const allBackups = await list_world_backups(props.instance.id)
		backups.value = allBackups.filter((backup) => backup.world === props.world?.path)
	} catch (error) {
		handleError(error)
		backups.value = []
	} finally {
		loading.value = false
	}
}

async function show() {
	pendingRestore.value = null
	modal.value?.show()
	await nextTick()
	await load()
}

function hide() {
	modal.value?.hide()
}

function resetPendingRestore() {
	pendingRestore.value = null
}

async function backupNow() {
	if (!props.world || props.world.locked || busy.value) return
	backingUp.value = true
	try {
		await backup_world(props.instance.id, props.world.path)
		addNotification({
			type: 'success',
			title: formatMessage(messages.backupCreated),
		})
		await load()
		emit('changed')
	} catch (error) {
		handleError(error)
	} finally {
		backingUp.value = false
	}
}

function askRestore(backup: WorldBackup) {
	if (!props.world || props.world.locked || busy.value) return
	pendingRestore.value = backup
}

async function confirmRestore() {
	if (!props.world || !pendingRestore.value || props.world.locked || busy.value) return
	restoring.value = true
	try {
		await restore_world_backup(props.instance.id, props.world.path, pendingRestore.value.filename)
		addNotification({
			type: 'success',
			title: formatMessage(messages.restored),
		})
		pendingRestore.value = null
		await load()
		emit('changed')
	} catch (error) {
		handleError(error)
	} finally {
		restoring.value = false
	}
}

defineExpose({ show, hide })
</script>
