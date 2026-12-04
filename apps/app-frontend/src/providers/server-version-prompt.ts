import { createContext } from '@modrinth/ui'

import type { LinkedServerTarget, ServerVersionMismatch } from '@/helpers/server-version'
import type { GameInstance } from '@/helpers/types'

export interface ServerVersionPromptRequest {
	instance: GameInstance
	target: LinkedServerTarget
	mismatch: ServerVersionMismatch
}

export interface ServerVersionPromptContext {
	confirm: (request: ServerVersionPromptRequest) => Promise<boolean>
}

const [injectServerVersionPrompt, provideServerVersionPrompt] =
	createContext<ServerVersionPromptContext>('root', 'serverVersionPrompt')

export { injectServerVersionPrompt, provideServerVersionPrompt }
