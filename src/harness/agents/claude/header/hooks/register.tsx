import type { Register } from 'claude-code'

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

export const register: Register = (on) => {
  on('ui.render', { component: 'Welcome' }, async ($, e) => {
    const { Box, Text } = $.ui.resolve(e)
    const { version, model, agent, cwd } = e.props
    const subagent = await $.env.get('INFERENCE_CLAUDE_SUBAGENT')
    const roles = [
      model && shortName(model),
      subagent && `subagents: ${shortName(subagent)}`,
      agent && `@${agent}`,
    ].filter(Boolean)
    return (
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
    )
  })
}
