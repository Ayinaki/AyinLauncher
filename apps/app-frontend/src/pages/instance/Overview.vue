<template>
	<div class="flex flex-col gap-4">
		<section
			class="flex flex-col gap-4 rounded-2xl border border-surface-5 bg-bg-raised p-5 sm:flex-row sm:items-center"
		>
			<Avatar
				:src="iconUrl"
				:alt="instance.name"
				:tint-by="instance.id"
				size="72px"
				class="shrink-0"
			/>
			<div class="min-w-0 flex-1">
				<h1 class="m-0 truncate text-2xl font-extrabold text-contrast">
					<MinecraftText :text="instance.name" />
				</h1>
				<p class="m-0 mt-1 text-sm font-medium text-secondary">
					{{ instance.loader }} {{ instance.game_version }}
				</p>
			</div>
			<span
				class="inline-flex w-fit items-center gap-1.5 rounded-full px-3 py-1.5 text-xs font-bold"
				:class="installStatus.class"
			>
				<CheckCircleIcon v-if="installStatus.ready" class="size-4" />
				<DownloadIcon v-else class="size-4" />
				{{ installStatus.label }}
			</span>
		</section>

		<section class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
			<div class="rounded-xl border border-surface-5 bg-bg-raised p-4">
				<div class="flex items-center gap-2 text-secondary">
					<BoxesIcon class="size-4" />
					<span class="text-xs font-bold uppercase tracking-wide">
						{{ formatMessage(messages.modsLabel) }}
					</span>
				</div>
				<p class="m-0 mt-2 text-2xl font-extrabold text-contrast">
					{{ modCountLabel }}
				</p>
			</div>

			<div class="rounded-xl border border-surface-5 bg-bg-raised p-4">
				<div class="flex items-center gap-2 text-secondary">
					<TimerIcon class="size-4" />
					<span class="text-xs font-bold uppercase tracking-wide">
						{{ formatMessage(messages.playtimeLabel) }}
					</span>
				</div>
				<p class="m-0 mt-2 text-2xl font-extrabold text-contrast">
					{{ playtimeLabel }}
				</p>
			</div>

			<div class="rounded-xl border border-surface-5 bg-bg-raised p-4">
				<div class="flex items-center gap-2 text-secondary">
					<TimerIcon class="size-4" />
					<span class="text-xs font-bold uppercase tracking-wide">
						{{ formatMessage(messages.lastPlayedLabel) }}
					</span>
				</div>
				<p class="m-0 mt-2 text-lg font-extrabold text-contrast">
					{{ lastPlayedLabel }}
				</p>
			</div>

			<div class="rounded-xl border border-surface-5 bg-bg-raised p-4">
				<div class="flex items-center gap-2 text-secondary">
					<UserIcon class="size-4" />
					<span class="text-xs font-bold uppercase tracking-wide">
						{{ formatMessage(messages.runningLabel) }}
					</span>
				</div>
				<div v-if="runningAccounts.length > 0" class="mt-2 flex flex-col gap-1.5">
					<div
						v-for="account in runningAccounts"
						:key="account.key"
						class="flex items-center gap-2 text-sm font-semibold text-contrast"
					>
						<Avatar
							v-if="account.id"
							:src="avatarUrl(account.id)"
							:alt="account.name"
							size="20px"
						/>
						<UserIcon v-else class="size-4 text-secondary" />
						<span class="truncate">{{ account.name }}</span>
					</div>
				</div>
				<p v-else class="m-0 mt-2 text-lg font-extrabold text-contrast">
					{{ formatMessage(messages.notRunning) }}
				</p>
			</div>
		</section>

		<div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)]">
			<section class="rounded-xl border border-surface-5 bg-bg-raised p-5">
				<h2 class="m-0 text-base font-extrabold text-contrast">
					{{ formatMessage(messages.detailsTitle) }}
				</h2>
				<dl class="mt-4 grid gap-3 text-sm">
					<div class="flex items-center justify-between gap-4">
						<dt class="text-secondary">{{ formatMessage(messages.loaderLabel) }}</dt>
						<dd class="m-0 font-semibold capitalize text-contrast">{{ instance.loader }}</dd>
					</div>
					<div class="flex items-center justify-between gap-4">
						<dt class="text-secondary">{{ formatMessage(messages.gameVersionLabel) }}</dt>
						<dd class="m-0 font-semibold text-contrast">{{ instance.game_version }}</dd>
					</div>
					<div class="flex items-center justify-between gap-4">
						<dt class="text-secondary">{{ formatMessage(messages.installStatusLabel) }}</dt>
						<dd class="m-0 font-semibold text-contrast">{{ installStatus.label }}</dd>
					</div>
					<div class="flex items-center justify-between gap-4">
						<dt class="text-secondary">{{ formatMessage(messages.lastPlayedLabel) }}</dt>
						<dd class="m-0 font-semibold text-contrast">{{ lastPlayedLabel }}</dd>
					</div>
				</dl>
			</section>

			<section class="rounded-xl border border-surface-5 bg-bg-raised p-5">
				<h2 class="m-0 text-base font-extrabold text-contrast">
					{{ formatMessage(messages.shortcutsTitle) }}
				</h2>
				<div class="mt-4 grid gap-2 sm:grid-cols-3">
					<RouterLink :to="basePath" class="shortcut-link">
						<BoxesIcon class="size-5" />
						<span>{{ formatMessage(messages.contentLink) }}</span>
					</RouterLink>
					<RouterLink :to="worldsPath" class="shortcut-link">
						<GlobeIcon class="size-5" />
						<span>{{ formatMessage(messages.worldsLink) }}</span>
					</RouterLink>
					<RouterLink :to="logsPath" class="shortcut-link">
						<TerminalSquareIcon class="size-5" />
						<span>{{ formatMessage(messages.logsLink) }}</span>
					</RouterLink>
				</div>
				<p class="m-0 mt-4 text-xs leading-relaxed text-secondary">
					{{ formatMessage(messages.shortcutsDescription) }}
				</p>
			</section>
		</div>
	</div>
</template>

<script setup lang="ts">
import {
	BoxesIcon,
	CheckCircleIcon,
	DownloadIcon,
	GlobeIcon,
	TerminalSquareIcon,
	TimerIcon,
	UserIcon,
} from '@modrinth/assets'
import { Avatar, defineMessages, useRelativeTime, useVIntl } from '@modrinth/ui'
import { convertFileSrc } from '@tauri-apps/api/core'
import dayjs from 'dayjs'
import { computed, onMounted, onUnmounted, ref } from 'vue'

import MinecraftText from '@/components/ui/MinecraftText.vue'
import { process_listener } from '@/helpers/events'
import { get_content_items } from '@/helpers/instance'
import { get_by_instance_id } from '@/helpers/process'
import type { GameInstance } from '@/helpers/types'

const props = defineProps<{
	instance: GameInstance
}>()

const { formatMessage } = useVIntl()
const formatRelativeTime = useRelativeTime()

const messages = defineMessages({
	modsLabel: {
		id: 'instance.overview.mods-label',
		defaultMessage: 'Mods',
	},
	playtimeLabel: {
		id: 'instance.overview.playtime-label',
		defaultMessage: 'Playtime',
	},
	lastPlayedLabel: {
		id: 'instance.overview.last-played-label',
		defaultMessage: 'Last played',
	},
	runningLabel: {
		id: 'instance.overview.running-label',
		defaultMessage: 'Running accounts',
	},
	detailsTitle: {
		id: 'instance.overview.details-title',
		defaultMessage: 'Instance details',
	},
	shortcutsTitle: {
		id: 'instance.overview.shortcuts-title',
		defaultMessage: 'Go to',
	},
	shortcutsDescription: {
		id: 'instance.overview.shortcuts-description',
		defaultMessage: 'Jump to the parts of this instance you use most.',
	},
	loaderLabel: {
		id: 'instance.overview.loader-label',
		defaultMessage: 'Loader',
	},
	gameVersionLabel: {
		id: 'instance.overview.game-version-label',
		defaultMessage: 'Game version',
	},
	installStatusLabel: {
		id: 'instance.overview.install-status-label',
		defaultMessage: 'Install status',
	},
	contentLink: {
		id: 'instance.overview.content-link',
		defaultMessage: 'Content',
	},
	worldsLink: {
		id: 'instance.overview.worlds-link',
		defaultMessage: 'Worlds',
	},
	logsLink: {
		id: 'instance.overview.logs-link',
		defaultMessage: 'Logs',
	},
	statusReady: {
		id: 'instance.overview.status-ready',
		defaultMessage: 'Ready to play',
	},
	statusInstalling: {
		id: 'instance.overview.status-installing',
		defaultMessage: 'Installing',
	},
	statusNotInstalled: {
		id: 'instance.overview.status-not-installed',
		defaultMessage: 'Not installed',
	},
	statusNeedsRepair: {
		id: 'instance.overview.status-needs-repair',
		defaultMessage: 'Needs repair',
	},
	statusUnknown: {
		id: 'instance.overview.status-unknown',
		defaultMessage: 'Status unknown',
	},
	modCount: {
		id: 'instance.overview.mod-count',
		defaultMessage: '{count, plural, one {# mod} other {# mods}}',
	},
	modCountUnavailable: {
		id: 'instance.overview.mod-count-unavailable',
		defaultMessage: 'Unavailable',
	},
	noPlaytime: {
		id: 'instance.overview.no-playtime',
		defaultMessage: 'None yet',
	},
	playtimeHours: {
		id: 'instance.overview.playtime-hours',
		defaultMessage: '{hours} h {minutes} m',
	},
	playtimeMinutes: {
		id: 'instance.overview.playtime-minutes',
		defaultMessage: '{minutes} m',
	},
	neverPlayed: {
		id: 'instance.overview.never-played',
		defaultMessage: 'Never',
	},
	notRunning: {
		id: 'instance.overview.not-running',
		defaultMessage: 'Not running',
	},
	unknownAccount: {
		id: 'instance.overview.unknown-account',
		defaultMessage: 'Unknown account',
	},
})

type RunningProcess = {
	uuid: string
	account_id?: string
	account_name?: string
}

type RunningAccount = {
	key: string
	id?: string
	name: string
}

const running = ref<RunningProcess[]>([])
const modCount = ref<number | null>(null)

const iconUrl = computed(() => {
	const path = props.instance.icon_path
	if (!path) return undefined
	if (/^(https?:|data:|blob:|asset:|tauri:)/.test(path)) return path
	const clean = path.startsWith('\\\\?\\') ? path.slice(4) : path
	return convertFileSrc(clean)
})

const basePath = computed(() => `/instance/${encodeURIComponent(props.instance.id)}`)
const worldsPath = computed(() => `${basePath.value}/worlds`)
const logsPath = computed(() => `${basePath.value}/logs`)

const runningAccounts = computed<RunningAccount[]>(() => {
	const seen = new Set<string>()
	const accounts: RunningAccount[] = []
	for (const process of running.value) {
		const name = process.account_name?.trim() || formatMessage(messages.unknownAccount)
		const key = process.account_id?.toLowerCase() || name.toLowerCase()
		if (seen.has(key)) continue
		seen.add(key)
		accounts.push({ key, id: process.account_id, name })
	}
	return accounts
})

const installStatus = computed(() => {
	const stage = props.instance.install_stage
	if (stage === 'installed') {
		return {
			label: formatMessage(messages.statusReady),
			ready: true,
			class: 'bg-green/10 text-green',
		}
	}
	if (stage.includes('installing')) {
		return {
			label: formatMessage(messages.statusInstalling),
			ready: false,
			class: 'bg-orange/10 text-orange',
		}
	}
	if (stage === 'not_installed') {
		return {
			label: formatMessage(messages.statusNotInstalled),
			ready: false,
			class: 'bg-surface-5 text-secondary',
		}
	}
	if (stage) {
		return {
			label: formatMessage(messages.statusNeedsRepair),
			ready: false,
			class: 'bg-red/10 text-red',
		}
	}
	return {
		label: formatMessage(messages.statusUnknown),
		ready: false,
		class: 'bg-surface-5 text-secondary',
	}
})

const playtimeLabel = computed(() => {
	const totalSeconds = props.instance.recent_time_played + props.instance.submitted_time_played
	if (!Number.isFinite(totalSeconds) || totalSeconds <= 0) {
		return formatMessage(messages.noPlaytime)
	}
	const totalMinutes = Math.floor(totalSeconds / 60)
	const hours = Math.floor(totalMinutes / 60)
	const minutes = totalMinutes % 60
	if (hours > 0) {
		return formatMessage(messages.playtimeHours, { hours, minutes })
	}
	return formatMessage(messages.playtimeMinutes, { minutes })
})

const lastPlayedLabel = computed(() => {
	if (!props.instance.last_played) return formatMessage(messages.neverPlayed)
	return formatRelativeTime(dayjs(props.instance.last_played).toISOString())
})

const modCountLabel = computed(() => {
	if (modCount.value === null) return formatMessage(messages.modCountUnavailable)
	return formatMessage(messages.modCount, { count: modCount.value })
})

function avatarUrl(id: string) {
	return `https://mc-heads.net/avatar/${id}/64`
}

async function refreshRunning() {
	try {
		const processes = await get_by_instance_id(props.instance.id)
		running.value = Array.isArray(processes) ? (processes as RunningProcess[]) : []
	} catch {
		running.value = []
	}
}

async function loadContent() {
	try {
		const content = await get_content_items(props.instance.id)
		modCount.value = Array.isArray(content)
			? content.filter((item) => item.project_type === 'mod').length
			: null
	} catch {
		modCount.value = null
	}
}

let unlistenProcess: (() => void) | undefined

onMounted(async () => {
	await Promise.all([refreshRunning(), loadContent()])
	unlistenProcess = await process_listener((event) => {
		if (event.instance_id === props.instance.id) {
			void refreshRunning()
		}
	})
})

onUnmounted(() => {
	unlistenProcess?.()
})
</script>

<style scoped>
.shortcut-link {
	display: flex;
	align-items: center;
	gap: 0.6rem;
	padding: 0.75rem;
	border: 1px solid var(--color-surface-5);
	border-radius: 0.75rem;
	background: var(--color-surface-4);
	color: var(--color-contrast);
	font-size: 0.875rem;
	font-weight: 700;
	text-decoration: none;
	transition:
		background 0.15s ease,
		border-color 0.15s ease;
}

.shortcut-link:hover {
	border-color: var(--color-brand);
	background: var(--color-surface-5);
}
</style>
