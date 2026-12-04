<script setup lang="ts">
import { SpinnerIcon, UserPlusIcon } from '@modrinth/assets'
import {
	Avatar,
	ButtonStyled,
	defineMessages,
	injectNotificationManager,
	useVIntl,
} from '@modrinth/ui'
import { Dropdown } from 'floating-vue'
import { computed, ref } from 'vue'

import { get_default_user, users } from '@/helpers/auth'
import { run } from '@/helpers/instance'
import { handleSevereError } from '@/store/error.js'

const props = defineProps<{
	instanceId: string
	runningAccountIds: string[]
	compact?: boolean
	disabled?: boolean
	launchAccount?: (accountId: string) => Promise<boolean> | boolean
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
})

const accounts = ref<MinecraftCredential[]>([])
const defaultUser = ref<string | null>(null)
const loading = ref(false)
const launchingId = ref<string | null>(null)
const dropdown = ref<InstanceType<typeof Dropdown> | null>(null)

const runningIds = computed(() => new Set(props.runningAccountIds.map((id) => id.toLowerCase())))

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
	const [user, accountList] = await Promise.all([
		get_default_user().catch(handleError),
		users().catch(handleError),
	])
	defaultUser.value = typeof user === 'string' ? user : null
	accounts.value = Array.isArray(accountList) ? accountList : []
	loading.value = false
}

async function launch(account: MinecraftCredential) {
	if (launchingId.value || props.disabled) return

	launchingId.value = account.profile.id
	try {
		let started = true
		if (props.launchAccount) {
			started = await props.launchAccount(account.profile.id)
		} else {
			await run(props.instanceId, null, account.profile.id)
		}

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
				<button
					v-tooltip="formatMessage(messages.launchAnother)"
					:aria-label="formatMessage(messages.launchAnother)"
					:disabled="disabled"
				>
					<UserPlusIcon />
					<span v-if="!compact">{{ formatMessage(messages.launchAnother) }}</span>
				</button>
			</ButtonStyled>
			<template #popper>
				<div class="max-h-[26rem] w-[22rem] overflow-y-auto rounded-xl bg-surface-4 p-2 shadow-lg">
					<p class="px-2 pt-1 text-sm font-bold text-contrast">
						{{ formatMessage(messages.launchAnother) }}
					</p>
					<p class="px-2 pt-1 pb-2 text-xs leading-normal text-secondary">
						{{ formatMessage(messages.note) }}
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
	</span>
</template>
