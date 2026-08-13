const REDACTED = '[REDACTED]'

/**
 * JSON-style keys whose string values are credentials or account identifiers.
 * Covers the snake_case, camelCase, and PascalCase forms used by the Microsoft,
 * Xbox, and Minecraft authentication endpoints. `token` deliberately comes last
 * so more specific keys like `access_token` match first.
 */
const SENSITIVE_KEYS =
	'access[_-]?token|refresh[_-]?token|id[_-]?token|client[_-]?secret|client[_-]?id|authorization|password|passwd|uhs|xtoken|user[_-]?token|title[_-]?token|device[_-]?token|token|user[_-]?id|foci|session[_-]?id'

// `"access_token": "value"` (or `'key': 'value'`), requiring a quoted value of
// at least four characters so short non-secret values (e.g. `"TokenType":"JWT"`)
// and bare mentions of key names in prose are left alone.
const KEY_VALUE_PATTERN = new RegExp(
	`(["'])(${SENSITIVE_KEYS})(["'])(\\s*[:=]\\s*)(["'])[^"']{4,}(["'])`,
	'gi',
)

// JWT-shaped strings: `eyJ<header>.<payload>.<signature>`.
const JWT_PATTERN = /eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}/g

// Microsoft account refresh tokens look like `M.R3_BAY.0.<long opaque string>`.
const REFRESH_TOKEN_PATTERN = /M\.R3_[A-Za-z0-9_.~-]{10,}/g

// Xbox Live bearer-style tokens: `XBL3.0 x=<user hash>;<token>`.
const XBL_TOKEN_PATTERN = /XBL3\.0 x=[A-Za-z0-9_-]+;[A-Za-z0-9_.~-]{10,}/g

/**
 * Replaces credential-shaped values (tokens, secrets, account identifiers) in
 * error text with a placeholder. Error messages from the auth flow can contain
 * raw authentication endpoint responses, so redact before embedding them in an
 * externally opened URL (e.g. a prefilled GitHub issue link), where they would
 * otherwise end up in browser history, logs, or referrer metadata.
 */
export function redactSensitiveData(text: string): string {
	if (!text) return text

	return text
		.replace(
			KEY_VALUE_PATTERN,
			(_, openQuote, key, closeKeyQuote, separator, openValueQuote, closeValueQuote) =>
				`${openQuote}${key}${closeKeyQuote}${separator}${openValueQuote}${REDACTED}${closeValueQuote}`,
		)
		.replace(JWT_PATTERN, REDACTED)
		.replace(REFRESH_TOKEN_PATTERN, REDACTED)
		.replace(XBL_TOKEN_PATTERN, REDACTED)
}
