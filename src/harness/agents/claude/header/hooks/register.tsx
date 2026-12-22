import type { Register } from 'claude-code'

const NAVY = '#2C4170'
const BLUE = '#3F6FB0'
const WHITE = '#FFFFFF'

// The mark of `src/menu/banner.rs`: a navy square with a `>_` prompt. Each
// character of a row is one pixel, and two rows of pixels make one line.
const MARK = [
  ' NNNNNNN ',
  'NNWNNNNNN',
  'NNNWNNNNN',
  'NNWNNWWNN',
  'NNNNNNNNN',
  ' NNNNNNN ',
]

const INK: Record<string, string | undefined> = { N: NAVY, W: WHITE }

function pixels(line: number) {
  const top = MARK[line * 2] ?? ''
  const bottom = MARK[line * 2 + 1] ?? ''
  return [...top].map((pixel, column) => {
    const [upper, lower] = [INK[pixel], INK[bottom[column] ?? ' ']]
    if (upper === undefined) {
      return lower === undefined ? { text: ' ' } : { text: '▄', color: lower }
    }
    return { text: '▀', color: upper, backgroundColor: lower }
  })
}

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
          {[0, 1, 2].map((line) => (
            <Text>
              {pixels(line).map(({ text, ...ink }) => (
                <Text {...ink}>{text}</Text>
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
