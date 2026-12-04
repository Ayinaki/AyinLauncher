<template>
	<div class="flex flex-col gap-4 h-full">
		<div v-if="isLive" class="flex flex-wrap items-center gap-3">
			<div
				v-if="accountNames.length > 1"
				class="flex flex-wrap items-center gap-2"
				role="group"
				:aria-label="formatMessage(messages.accountFilter)"
			>
				<span class="text-sm font-semibold text-secondary">
					{{ formatMessage(messages.accountFilter) }}
				</span>
				<FilterPills v-model="selectedAccounts" :options="accountOptions">
					<template #all>{{ formatMessage(messages.allAccounts) }}</template>
				</FilterPills>
			</div>
			<ButtonStyled v-if="accountFilterActive" type="outlined">
				<button :disabled="fullSharing || offline" @click="shareFullLog">
					<ShareIcon class="size-4" />
					{{ formatMessage(messages.shareFullLog) }}
				</button>
			</ButtonStyled>
		</div>
		<p v-else-if="accountNames.length > 1" class="text-sm text-secondary">
			{{ formatMessage(messages.liveOnly) }}
		</p>
		<ConsolePageLayout />
		<ShareModal
			ref="fullShareModal"
			:header="formatMessage(messages.shareLogs)"
			link
			:social-buttons="false"
		/>
	</div>
</template>

<script setup>
import { ShareIcon } from '@modrinth/assets'
import {
	ButtonStyled,
	ConsolePageLayout,
	defineMessages,
	FilterPills,
	injectModrinthClient,
	injectNotificationManager,
	provideConsoleManager,
	ShareModal,
	useVIntl,
} from '@modrinth/ui'
import { computed, onUnmounted, ref, shallowRef, triggerRef, watch } from 'vue'
import { useRoute } from 'vue-router'

import { useInstanceConsole } from '@/composables/useInstanceConsole'
import { log_listener, process_listener } from '@/helpers/events.js'
import { delete_logs_by_filename, get_output_by_filename } from '@/helpers/logs.js'
import { get_by_instance_id } from '@/helpers/process'

const client = injectModrinthClient()
const { formatMessage } = useVIntl()
const { addNotification, handleError } = injectNotificationManager()
const route = useRoute()

const messages = defineMessages({
	accountFilter: {
		id: 'app.instance.logs.account-filter',
		defaultMessage: 'Account',
	},
	allAccounts: {
		id: 'app.instance.logs.all-accounts',
		defaultMessage: 'All accounts',
	},
	liveOnly: {
		id: 'app.instance.logs.account-filter-live-only',
		defaultMessage: 'Account filtering is available on the live log.',
	},
	shareFullLog: {
		id: 'app.instance.logs.share-full-log',
		defaultMessage: 'Share full log',
	},
	shareFullLogFailed: {
		id: 'app.instance.logs.share-full-log-failed',
		defaultMessage: 'Failed to share full log',
	},
	shareLogs: {
		id: 'app.instance.logs.share-logs',
		defaultMessage: 'Share Logs',
	},
})

const props = defineProps({
	instance: {
		type: Object,
		default() {
			return {}
		},
	},
	options: {
		type: Object,
		default() {
			return {}
		},
	},
	offline: {
		type: Boolean,
		default() {
			return false
		},
	},
	playing: {
		type: Boolean,
		default() {
			return false
		},
	},
	installed: {
		type: Boolean,
		default() {
			return false
		},
	},
})

const instanceId = computed(() => route.params.id)
const {
	liveConsole,
	historicalConsole,
	hydrate,
	getHistoricalLogs,
	getHistoricalContent,
	invalidate,
	clearLive,
} = useInstanceConsole(instanceId.value)

await hydrate()

function buildLogList(rawLogs) {
	return [
		{ name: 'Live Log', live: true },
		...rawLogs
			.filter(
				(log) =>
					log.filename !== 'latest_stdout.log' &&
					log.filename !== 'latest_stdout' &&
					log.filename !== 'launcher_log.txt' &&
					(log.output == null || log.output !== '') &&
					(log.filename.includes('.log') || log.filename.endsWith('.txt')),
			)
			.map((log) => ({
				...log,
				name: log.filename || 'Unknown',
			})),
	]
}

const logs = ref(buildLogList([]))

void getHistoricalLogs()
	.then((allLogs) => {
		logs.value = buildLogList(allLogs)
	})
	.catch(handleError)

const selectedLogIndex = ref(0)
const isLive = computed(() => selectedLogIndex.value === 0)

const accountNames = ref([])
const selectedAccount = ref(null)
const selectedAccounts = computed({
	get: () => (selectedAccount.value ? [selectedAccount.value] : []),
	set: (values) => {
		selectedAccount.value = values.length > 0 ? values[values.length - 1] : null
	},
})
const accountOptions = computed(() => accountNames.value.map((name) => ({ id: name, label: name })))
const accountFilterActive = computed(() => isLive.value && selectedAccount.value !== null)

function rememberAccount(name) {
	if (typeof name !== 'string' || !name || accountNames.value.includes(name)) return
	accountNames.value = [...accountNames.value, name].sort((a, b) => a.localeCompare(b))
}

function extractAccountTag(text) {
	const log4j = /^(?:\S+ )?\[[^\]]*\/[^\]]*\]: \[([^\]]+)\]/.exec(text)
	if (log4j) return log4j[1]

	const direct = /^\[([^\]]+)\]/.exec(text)?.[1]
	if (!direct || /^\d{1,2}:\d{2}:\d{2}$/.test(direct)) return null
	return direct
}

function lineMatchesAccount(text, account) {
	const tag = `[${account}]`
	if (text.startsWith(tag)) return true
	const index = text.indexOf(tag)
	if (index <= 0) return false
	return /^(?:\S+ )?\[[^\]]*\/[^\]]*\]: $/.test(text.slice(0, index))
}

async function refreshAccountNames() {
	const processes = await get_by_instance_id(instanceId.value).catch(() => null)
	if (!Array.isArray(processes)) return
	for (const process of processes) rememberAccount(process?.account_name)
}

void refreshAccountNames()

const filteredLogs = computed(() =>
	props.playing ? logs.value.filter((l) => l.live || l.name !== 'latest.log') : logs.value,
)

const logSources = computed(() =>
	filteredLogs.value.map((l, i) => ({
		id: String(i),
		name: l?.name ?? `Log ${i}`,
		live: l?.live ?? false,
	})),
)

// Keep the console buffer intact. Only the view passed to ConsolePageLayout is filtered,
// so crash analysis and the full-log share action still see every line. The filtered view
// is updated in place so the terminal can append instead of rewriting on every log batch.
const logLines = shallowRef([])
let displayedSource = null
let displayedFilterKey = ''
let displayedScannedCount = 0

function syncDisplayedLines() {
	const source = isLive.value ? liveConsole.output.value : historicalConsole.output.value
	const key = isLive.value
		? `live:${selectedAccount.value ?? ''}`
		: `historical:${selectedLogIndex.value}`

	if (!isLive.value || !selectedAccount.value) {
		displayedSource = source
		displayedFilterKey = key
		displayedScannedCount = source.length
		if (logLines.value !== source) {
			logLines.value = source
		} else {
			triggerRef(logLines)
		}
		return
	}

	const account = selectedAccount.value
	const lastSourceLine = source[source.length - 1]
	const lastDisplayedLine = logLines.value[logLines.value.length - 1]
	const wrappedAtCapacity =
		source.length === displayedScannedCount && lastSourceLine !== lastDisplayedLine
	if (
		source !== displayedSource ||
		key !== displayedFilterKey ||
		source.length < displayedScannedCount ||
		wrappedAtCapacity
	) {
		logLines.value = source.filter((line) => lineMatchesAccount(line.text, account))
		displayedSource = source
		displayedFilterKey = key
		displayedScannedCount = source.length
		return
	}

	let appended = false
	for (let i = displayedScannedCount; i < source.length; i++) {
		if (lineMatchesAccount(source[i].text, account)) {
			logLines.value.push(source[i])
			appended = true
		}
	}
	displayedScannedCount = source.length
	if (appended) triggerRef(logLines)
}

const stopDisplaySync = watch(
	[() => liveConsole.output.value, () => historicalConsole.output.value, isLive, selectedAccount],
	syncDisplayedLines,
	{ immediate: true },
)

let scannedLineCount = 0
const stopAccountScan = watch(
	() => liveConsole.output.value,
	(lines) => {
		if (lines.length < scannedLineCount) scannedLineCount = 0
		for (let i = scannedLineCount; i < lines.length; i++) {
			const account = extractAccountTag(lines[i].text)
			if (account) rememberAccount(account)
		}
		scannedLineCount = lines.length
	},
	{ immediate: true },
)

const fullShareModal = ref(null)
const fullSharing = ref(false)

async function shareFullLog() {
	if (fullSharing.value || props.offline) return
	const content = liveConsole.output.value.map((line) => line.text).join('\n')
	if (!content) return

	fullSharing.value = true
	try {
		const data = await client.mclogs.logs_v1.create(content)
		if (data.url) fullShareModal.value?.show(data.url)
	} catch (error) {
		console.error('Failed to share full log:', error)
		addNotification({
			type: 'error',
			title: formatMessage(messages.shareFullLogFailed),
			text: typeof error === 'string' ? error : '',
		})
	} finally {
		fullSharing.value = false
	}
}

const crashAnalysis = ref(null)

async function analyseForCrash() {
	const lines = liveConsole.output.value
	if (lines.length === 0) return

	const content = lines.map((l) => l.text).join('\n')
	try {
		const data = await client.mclogs.insights_v1.analyse(content)
		if (data.analysis?.problems?.length > 0) {
			crashAnalysis.value = data
		}
	} catch {
		// Crash analysis is best-effort
	}
}

const selectedLog = computed(() => filteredLogs.value[selectedLogIndex.value])

const deleteDisabled = computed(() => {
	const log = selectedLog.value
	if (!log || log.live) return true
	return log.filename === 'latest.log' && props.playing
})

async function deleteSelectedLog() {
	const log = selectedLog.value
	if (!log || log.live) return
	await delete_logs_by_filename(props.instance.id, log.log_type, log.filename)
	invalidate()
	const freshLogs = await getHistoricalLogs()
	logs.value = buildLogList(freshLogs)
	selectedLogIndex.value = 0
}

provideConsoleManager({
	logLines,
	logSources,
	activeLogSourceIndex: selectedLogIndex,
	showCommandInput: false,
	loading: ref(false),
	onClear: () => {
		if (!isLive.value) return
		void clearLive()
	},
	onDelete: deleteSelectedLog,
	deleteDisabled,
	deleteDisabledTooltip: 'Cannot delete latest.log while the instance is running',
	shareDisabled: computed(() => props.offline || accountFilterActive.value),
	emptyStateType: 'instance',
	crashAnalysis,
	onDismissCrash: () => {
		crashAnalysis.value = null
	},
})

watch(selectedLogIndex, async (newIndex) => {
	if (newIndex === 0) return
	const log = filteredLogs.value[newIndex]
	if (!log) return

	const cached = getHistoricalContent(log.filename)
	if (cached) {
		historicalConsole.clear()
		historicalConsole.addLegacyLog(cached)
		return
	}

	const output = await get_output_by_filename(props.instance.id, log.log_type, log.filename).catch(
		handleError,
	)
	if (output) {
		historicalConsole.clear()
		historicalConsole.addLegacyLog(output)
	}
})

selectedLogIndex.value = 0

if (!props.playing) {
	void analyseForCrash()
}

function withAccountTag(message, accountName) {
	if (!message || !accountName) return message
	return message
		.split('\n')
		.map((line) => (line ? `[${accountName}] ${line}` : line))
		.join('\n')
}

const unlistenLog = await log_listener((payload) => {
	if (payload.instance_id !== instanceId.value) return

	rememberAccount(payload.account_name)
	const message = withAccountTag(payload.message, payload.account_name)
	if (payload.type === 'log4j') {
		liveConsole.addLog4jEvent({
			...payload,
			message,
			throwable: withAccountTag(payload.throwable, payload.account_name),
		})
	} else if (payload.type === 'legacy') {
		liveConsole.addLegacyLog(message)
	}
})

const unlistenProcesses = await process_listener(async (e) => {
	if (e.instance_id !== instanceId.value) return
	if (e.event === 'launched') {
		const processes = await get_by_instance_id(instanceId.value).catch(() => null)
		if (Array.isArray(processes) && processes.length <= 1) {
			liveConsole.clear()
		}
		void refreshAccountNames()
		invalidate()
		selectedLogIndex.value = 0
	}
	if (e.event === 'finished') {
		invalidate()
		const freshLogs = await getHistoricalLogs()
		logs.value = buildLogList(freshLogs)
		void analyseForCrash()
	}
})

onUnmounted(() => {
	stopDisplaySync()
	stopAccountScan()
	unlistenLog()
	unlistenProcesses()
})
</script>
