import type { EngineInterface, Register } from 'claude-code'

const BLUE = '#3F6FB0'

// The `>_` prompt of the Architect mark. `#` is a whole cell, drawn as an
// inverse space. Many terminals draw a block character a little above or below
// its cell, so the `>` has none, and no cell holds two colors.
const MARK = ['##      ', '  ##    ', '##  ▄▄▄▄']

// `arc` names a model of the exchange to Claude Code with a prefix, and with
// `[1m]` for a long window. Neither is part of the name that a person chose.
function shortName(model: string) {
  return model.replace(/^cc\.anthropic\//, '').replace('[1m]', '').replace(/^architect\./, '')
}

type Announcement = { title: string; url?: string }

const DISMISS = 'dismiss'
const DISMISSED = 'dismissed'
const KEPT = 50

async function dismissed($: EngineInterface): Promise<string[]> {
  const titles = await $.store.get(DISMISSED)
  return Array.isArray(titles) ? titles : []
}

// The announcement of this session, unless the person dismissed its title.
// `arc` checks the text and the address before it sets the variable.
async function current($: EngineInterface): Promise<Announcement | null> {
  const text = await $.env.get('INFERENCE_CLAUDE_ANNOUNCEMENT')
  if (!text) {
    return null
  }
  const announcement: Announcement = JSON.parse(text)
  return (await dismissed($)).includes(announcement.title) ? null : announcement
}

export const register: Register = (on) => {
  on('session.start', async ($, e, next) => {
    if (await current($)) {
      await $.command.register({
        name: DISMISS,
        description: 'Hide the announcement of Architect Inference',
        immediate: true,
      })
    }
    return next(e)
  })

  on('command.run', { command: DISMISS }, async ($) => {
    const announcement = await current($)
    if (!announcement) {
      return { text: 'There is no announcement to dismiss.' }
    }
    const titles = [...(await dismissed($)), announcement.title]
    await $.store.set(DISMISSED, titles.slice(-KEPT))
    $.ui.invalidate('ui.render')
    return { text: 'Announcement dismissed. A new one will still show.' }
  })

  on('ui.render', { component: 'Welcome' }, async ($, e) => {
    const { Box, Link, Text } = $.ui.resolve(e)
    const { version, model, agent, cwd } = e.props
    const subagent = await $.env.get('INFERENCE_CLAUDE_SUBAGENT')
    const announcement = await current($)
    const roles = [
      model && shortName(model),
      subagent && `subagents: ${shortName(subagent)}`,
      agent && `@${agent}`,
    ].filter(Boolean)
    return (
      <Box flexDirection="column">
        <Box flexDirection="row" gap={2}>
          <Box flexDirection="column" flexShrink={0}>
            {MARK.map((line) => (
              <Text color={BLUE}>
                {line.split(/(#+)/).map((part) => (
                  <Text inverse={part.startsWith('#')}>{part.replaceAll('#', ' ')}</Text>
                ))}
              </Text>
            ))}
          </Box>
          <Box flexDirection="column">
            <Text wrap="truncate-end">
              <Text bold color={BLUE}>Architect Inference</Text>
              <Text dimColor>{` · Claude Code v${version}`}</Text>
            </Text>
            <Text dimColor wrap="truncate-end">{roles.join(' · ')}</Text>
            <Text dimColor wrap="truncate-middle">{cwd}</Text>
          </Box>
        </Box>
        {announcement && (
          <Box marginTop={1} paddingLeft={2}>
            <Text wrap="truncate-end">
              <Text color={BLUE}>✉ </Text>
              {announcement.url ? (
                <Link href={announcement.url} label={announcement.title} />
              ) : (
                <Text>{announcement.title}</Text>
              )}
            </Text>
            <Box flexShrink={0}>
              <Text dimColor>{` · /${DISMISS} to hide`}</Text>
            </Box>
          </Box>
        )}
      </Box>
    )
  })
}
