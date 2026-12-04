<template>
	<NewModal
		ref="modal"
		:header="formatMessage(messages.title)"
		max-width="560px"
		:on-hide="handleHide"
	>
		<div v-if="request" class="flex flex-col gap-4">
			<p v-if="request.mismatch.kind === 'vanilla'" class="m-0">
				{{
					formatMessage(messages.vanillaBody, {
						installed: request.mismatch.installed,
						server: request.mismatch.server,
					})
				}}
			</p>
			<p v-else class="m-0">
				{{ formatMessage(messages.modpackBody) }}
			</p>

			<p v-if="checkingClients" class="m-0 text-sm text-secondary">
				{{ formatMessage(messages.checkingGame) }}
			</p>
			<p v-else-if="runningClients < 0" class="m-0 text-sm text-secondary">
				{{ formatMessage(messages.cannotCheckRunning) }}
			</p>
			<p v-else-if="runningClients > 0" class="m-0 text-sm text-secondary">
				{{ formatMessage(messages.closeGameToUpdate) }}
			</p>

			<div class="flex flex-wrap justify-end gap-2">
				<ButtonStyled type="outlined">
					<button :disabled="updating" @click="cancel">
						{{ formatMessage(messages.cancel) }}
					</button>
				</ButtonStyled>
				<ButtonStyled color="brand">
					<button :disabled="updating || checkingClients || runningClients !== 0" @click="update">
						<SpinnerIcon v-if="updating" class="animate-spin" aria-hidden="true" />
						<DownloadIcon v-else aria-hidden="true" />
						{{ formatMessage(messages.update) }}
					</button>
				</ButtonStyled>
				<ButtonStyled type="outlined">
					<button :disabled="countdown > 0 || updating" @click="launchAnyway">
						{{
							countdown > 0
								? formatMessage(messages.launchAnywayCountdown, { seconds: countdown })
								: formatMessage(messages.launchAnyway)
						}}
					</button>
				</ButtonStyled>
			</div>
		</div>
	</NewModal>
</template>

<script setup lang="ts">
import { DownloadIcon, SpinnerIcon } from '@modrinth/assets'
import {
	ButtonStyled,
	defineMessages,
	injectNotificationManager,
	NewModal,
	useVIntl,
} from '@modrinth/ui'
import { onUnmounted, ref } from 'vue'

import { get_by_instance_id } from '@/helpers/process'
import { RunningInstanceError, updateInstanceToServerVersion } from '@/helpers/server-version'
import type { ServerVersionPromptRequest } from '@/providers/server-version-prompt'
import { handleSevereError } from '@/store/error.js'

const { formatMessage } = useVIntl()
const { addNotification } = injectNotificationManager()

const messages = defineMessages({
	title: {
		id: 'app.instance.server-version-mismatch.title',
		defaultMessage: 'Version mismatch',
	},
	vanillaBody: {
		id: 'app.instance.server-version-mismatch.vanilla-body',
		defaultMessage:
			'This instance is on Minecraft {installed}, but the linked server advertises {server}. Launching the installed version may fail to join.',
	},
	modpackBody: {
		id: 'app.instance.server-version-mismatch.modpack-body',
		defaultMessage:
			'This instance is on a different modpack version than the linked server advertises. Launching the installed version may fail to join.',
	},
	cancel: {
		id: 'app.instance.server-version-mismatch.cancel',
		defaultMessage: 'Cancel',
	},
	update: {
		id: 'app.instance.server-version-mismatch.update',
		defaultMessage: 'Update instance',
	},
	closeGameToUpdate: {
		id: 'app.instance.server-version-mismatch.close-game-to-update',
		defaultMessage: 'Close the running game before updating this instance.',
	},
	cannotCheckRunning: {
		id: 'app.instance.server-version-mismatch.cannot-check-running',
		defaultMessage:
			'Could not check whether the game is running. Close it before updating this instance.',
	},
	checkingGame: {
		id: 'app.instance.server-version-mismatch.checking-game',
		defaultMessage: 'Checking whether the game is running...',
	},
	updateBlocked: {
		id: 'app.instance.server-version-mismatch.update-blocked',
		defaultMessage: 'The instance is still running',
	},
	updateComplete: {
		id: 'app.instance.server-version-mismatch.update-complete',
		defaultMessage: 'Instance updated',
	},
	updateCompleteText: {
		id: 'app.instance.server-version-mismatch.update-complete-description',
		defaultMessage: 'The instance now matches the server version. Press Play again to join.',
	},
	launchAnyway: {
		id: 'app.instance.server-version-mismatch.launch-anyway',
		defaultMessage: 'Launch anyway',
	},
	launchAnywayCountdown: {
		id: 'app.instance.server-version-mismatch.launch-anyway-countdown',
		defaultMessage: 'Launch anyway ({seconds}s)',
	},
})

const modal = ref<InstanceType<typeof NewModal>>()
const request = ref<ServerVersionPromptRequest | null>(null)
const countdown = ref(0)
const updating = ref(false)
const checkingClients = ref(false)
const runningClients = ref(0)

let countdownTimer: ReturnType<typeof setInterval> | null = null
let resolvePrompt: ((proceed: boolean) => void) | null = null

function clearCountdown() {
	if (countdownTimer) {
		clearInterval(countdownTimer)
		countdownTimer = null
	}
}

function startCountdown() {
	clearCountdown()
	countdown.value = 5
	countdownTimer = setInterval(() => {
		countdown.value -= 1
		if (countdown.value <= 0) {
			countdown.value = 0
			clearCountdown()
		}
	}, 1000)
}

function settle(proceed: boolean) {
	const resolve = resolvePrompt
	resolvePrompt = null
	clearCountdown()
	modal.value?.hide()
	resolve?.(proceed)
}

function handleHide() {
	if (!resolvePrompt) return
	const resolve = resolvePrompt
	resolvePrompt = null
	clearCountdown()
	resolve(false)
}

function cancel() {
	settle(false)
}

function launchAnyway() {
	if (countdown.value > 0 || updating.value) return
	settle(true)
}

async function update() {
	if (!request.value || updating.value || checkingClients.value || runningClients.value !== 0) {
		return
	}

	updating.value = true
	try {
		await updateInstanceToServerVersion(request.value.instance, request.value.target)
		addNotification({
			type: 'success',
			title: formatMessage(messages.updateComplete),
			text: formatMessage(messages.updateCompleteText),
		})
		settle(false)
	} catch (error) {
		if (error instanceof RunningInstanceError) {
			runningClients.value = 1
			addNotification({
				type: 'warning',
				title: formatMessage(messages.updateBlocked),
				text: formatMessage(messages.closeGameToUpdate),
			})
		} else {
			handleSevereError(error, { instanceId: request.value.instance.id })
		}
	} finally {
		updating.value = false
	}
}

function confirmPrompt(nextRequest: ServerVersionPromptRequest): Promise<boolean> {
	if (resolvePrompt) return Promise.resolve(false)

	request.value = nextRequest
	updating.value = false
	checkingClients.value = true
	runningClients.value = 0
	get_by_instance_id(nextRequest.instance.id)
		.then((running) => {
			if (request.value !== nextRequest) return
			runningClients.value = Array.isArray(running) ? running.length : -1
		})
		.catch(() => {
			if (request.value === nextRequest) runningClients.value = -1
		})
		.finally(() => {
			if (request.value === nextRequest) checkingClients.value = false
		})
	const result = new Promise<boolean>((resolve) => {
		resolvePrompt = resolve
	})
	modal.value?.show()
	startCountdown()
	return result
}

onUnmounted(() => {
	clearCountdown()
	resolvePrompt?.(false)
	resolvePrompt = null
})

defineExpose({ confirm: confirmPrompt })
</script>
