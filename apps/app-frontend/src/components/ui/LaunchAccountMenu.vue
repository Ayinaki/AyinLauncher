<script setup lang="ts">
import { PlayIcon, SpinnerIcon, UserPlusIcon } from '@modrinth/assets'
import {
	Avatar,
	ButtonStyled,
	defineMessages,
	injectNotificationManager,
	NewModal,
	useVIntl,
} from '@modrinth/ui'
import { Dropdown } from 'floating-vue'
import { computed, ref } from 'vue'

import { get_default_user, users } from '@/helpers/auth'
import { get_available_memory } from '@/helpers/jre'
import { get as getSettings } from '@/helpers/settings'
import { handleSevereError } from '@/store/error.js'

const props = defineProps<{
	instanceId: string
	runningAccountIds: string[]
	compact?: boolean
	firstLaunch?: boolean
	memoryMb?: number
	disabled?: boolean
	launchAccount: (accountId: string) => Promise<boolean> | boolean
}>()

const emit = defineEmits<{
	launched: []
}>()

const { formatMessage } = useVIntl()
const { handleError } = injectNotificationManager()

type MinecraftCredential = {
	profile: {
		id: string
		name: string
	}
}

const messages = defineMessages({
	launchAnother: {
		id: 'app.instance.launch-another-account',
		defaultMessage: 'Launch another account',
	},
	playAs: {
		id: 'app.instance.play-as-account',
		defaultMessage: 'Play as...',
	},
	firstLaunchNote: {
		id: 'app.instance.play-as-account-note',
		defaultMessage:
			'Choose the account for the first client. You can launch another account after it starts.',
	},
	note: {
		id: 'app.instance.launch-another-account-note',
		defaultMessage:
			'This starts a second client from the same instance folder. Only one client can open a singleplayer world at a time, and each client uses the memory allocated to the instance.',
	},
	noOtherAccounts: {
		id: 'app.instance.no-other-accounts',
		defaultMessage: 'No other accounts are available. Add one from the account card.',
	},
	allAccountsRunning: {
		id: 'app.instance.all-accounts-running',
		defaultMessage: 'All signed-in accounts are already running this instance.',
	},
	loadingAccounts: {
		id: 'app.instance.loading-accounts',
		defaultMessage: 'Loading accounts...',
	},
	defaultAccount: {
		id: 'app.instance.default-account',
		defaultMessage: 'Default',
	},
	memoryTitle: {
		id: 'app.instance.memory-warning.title',
		defaultMessage: 'Low memory warning',
	},
	memoryBody: {
		id: 'app.instance.memory-warning.body',
		defaultMessage:
			'Only about {available} MB of system memory is free. This client may need around {needed} MB, and {clients, plural, one {one client} other {# clients}} would be running. The game may stutter or crash.',
	},
	memoryHint: {
		id: 'app.instance.memory-warning.hint',
		defaultMessage:
			'Close other apps or lower the instance memory in Java and memory settings, then try again.',
	},
	memoryCancel: {
		id: 'app.instance.memory-warning.cancel',
		defaultMessage: 'Cancel',
	},
	memoryLaunchAnyway: {
		id: 'app.instance.memory-warning.launch-anyway',
		defaultMessage: 'Launch anyway',
	},
})

const accounts = ref<MinecraftCredential[]>([])
const defaultUser = ref<string | null>(null)
const loading = ref(false)
const launchingId = ref<string | null>(null)
const dropdown = ref<InstanceType<typeof Dropdown> | null>(null)
const settingsMemoryMb = ref<number | null>(null)
const memoryModal = ref<InstanceType<typeof NewModal> | null>(null)
const memoryWarning = ref<{
	available: number
	needed: number
	clients: number
} | null>(null)
const pendingAccount = ref<MinecraftCredential | null>(null)

const label = computed(() =>
	formatMessage(props.firstLaunch ? messages.playAs : messages.launchAnother),
)
const note = computed(() =>
	formatMessage(props.firstLaunch ? messages.firstLaunchNote : messages.note),
)

const runningIds = computed(() => new Set(props.runningAccountIds.map((id) => id.toLowerCase())))
const effectiveMemoryMb = computed(() => props.memoryMb ?? settingsMemoryMb.value)

const availableAccounts = computed(() =>
	accounts.value
		.filter((account) => !runningIds.value.has(account.profile.id.toLowerCase()))
		.sort((a, b) => {
			const aDefault = a.profile.id === defaultUser.value ? 1 : 0
			const bDefault = b.profile.id === defaultUser.value ? 1 : 0
			return bDefault - aDefault || a.profile.name.localeCompare(b.profile.name)
		}),
)

async function loadAccounts() {
	if (loading.value) return

	loading.value = true
	const [user, accountList, settings] = await Promise.all([
		get_default_user().catch(handleError),
		users().catch(handleError),
		getSettings().catch(() => null),
	])
	defaultUser.value = typeof user === 'string' ? user : null
	accounts.value = Array.isArray(accountList) ? accountList : []
	settingsMemoryMb.value = settings?.memory.maximum ?? null
	loading.value = false
}

async function checkMemory() {
	const memoryMb = effectiveMemoryMb.value
	if (!memoryMb || memoryMb <= 0) return null

	const availableKb = await get_available_memory().catch(() => null)
	if (availableKb == null) return null

	const available = Math.floor(availableKb / 1024)
	const needed = Math.ceil(memoryMb * 1.25) + 512
	if (available - needed >= 1024) return null

	return {
		available,
		needed,
		clients: props.runningAccountIds.length + 1,
	}
}

async function launch(account: MinecraftCredential) {
	if (launchingId.value || props.disabled) return

	const warning = await checkMemory()
	if (warning) {
		pendingAccount.value = account
		memoryWarning.value = warning
		dropdown.value?.hide()
		memoryModal.value?.show()
		return
	}

	await start(account)
}

async function start(account: MinecraftCredential) {
	if (launchingId.value || props.disabled) return

	launchingId.value = account.profile.id
	try {
		const started = await props.launchAccount(account.profile.id)

		dropdown.value?.hide()
		if (!started) {
			await loadAccounts()
			return
		}

		emit('launched')
	} catch (error) {
		handleSevereError(error, { instanceId: props.instanceId })
		await loadAccounts()
	} finally {
		launchingId.value = null
	}
}

function resetPendingMemory() {
	pendingAccount.value = null
	memoryWarning.value = null
}

async function confirmMemoryWarning() {
	const account = pendingAccount.value
	resetPendingMemory()
	memoryModal.value?.hide()
	if (account) await start(account)
}

function avatarUrl(id: string) {
	return `https://mc-heads.net/avatar/${id}/64`
}
</script>

<template>
	<span class="inline-flex shrink-0" @click.stop>
		<Dropdown
			ref="dropdown"
			placement="bottom-end"
			:triggers="['click']"
			:hide-triggers="['click']"
			@show="loadAccounts"
		>
			<ButtonStyled
				:color="compact ? 'standard' : 'brand'"
				:circular="compact"
				:size="compact ? undefined : 'large'"
			>
				<button v-tooltip="label" :aria-label="label" :disabled="disabled">
					<PlayIcon v-if="firstLaunch" />
					<UserPlusIcon v-else />
					<span v-if="!compact">{{ label }}</span>
				</button>
			</ButtonStyled>
			<template #popper>
				<div class="max-h-[26rem] w-[22rem] overflow-y-auto rounded-xl bg-surface-4 p-2 shadow-lg">
					<p class="px-2 pt-1 text-sm font-bold text-contrast">
						{{ label }}
					</p>
					<p class="px-2 pt-1 pb-2 text-xs leading-normal text-secondary">
						{{ note }}
					</p>
					<p v-if="loading" class="px-2 py-3 text-sm text-secondary">
						{{ formatMessage(messages.loadingAccounts) }}
					</p>
					<p v-else-if="availableAccounts.length === 0" class="px-2 py-3 text-sm text-secondary">
						{{
							formatMessage(
								accounts.length > 0 ? messages.allAccountsRunning : messages.noOtherAccounts,
							)
						}}
					</p>
					<template v-else>
						<button
							v-for="account in availableAccounts"
							:key="account.profile.id"
							class="flex w-full items-center gap-2 rounded-lg px-2 py-2 text-left text-sm text-contrast hover:bg-surface-5 disabled:opacity-50"
							:disabled="disabled || launchingId !== null"
							@click="launch(account)"
						>
							<Avatar
								:src="avatarUrl(account.profile.id)"
								:alt="account.profile.name"
								size="24px"
							/>
							<span class="truncate">{{ account.profile.name }}</span>
							<span
								v-if="account.profile.id === defaultUser"
								class="ml-auto rounded-full bg-surface-5 px-2 py-0.5 text-xs font-semibold text-secondary"
							>
								{{ formatMessage(messages.defaultAccount) }}
							</span>
							<SpinnerIcon
								v-if="launchingId === account.profile.id"
								class="ml-auto size-4 shrink-0 animate-spin"
							/>
						</button>
					</template>
				</div>
			</template>
		</Dropdown>

		<NewModal
			ref="memoryModal"
			:header="formatMessage(messages.memoryTitle)"
			max-width="520px"
			:on-hide="resetPendingMemory"
		>
			<p class="text-secondary">
				{{
					formatMessage(messages.memoryBody, {
						available: memoryWarning?.available ?? 0,
						needed: memoryWarning?.needed ?? 0,
						clients: memoryWarning?.clients ?? 0,
					})
				}}
			</p>
			<p class="mt-2 text-sm text-secondary">
				{{ formatMessage(messages.memoryHint) }}
			</p>
			<template #actions>
				<div class="flex justify-end gap-2">
					<ButtonStyled>
						<button @click="memoryModal?.hide()">
							{{ formatMessage(messages.memoryCancel) }}
						</button>
					</ButtonStyled>
					<ButtonStyled color="brand">
						<button @click="confirmMemoryWarning">
							{{ formatMessage(messages.memoryLaunchAnyway) }}
						</button>
					</ButtonStyled>
				</div>
			</template>
		</NewModal>
	</span>
</template>
