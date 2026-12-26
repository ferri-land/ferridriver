// A failure as text for a coding agent.

import { type Result, type Step, type Test, fullTitle } from '../model';
import { duration, plain } from './format';

function failingSteps(steps: Step[], depth = 0): string[] {
  return steps.flatMap(step => {
    const inner = failingSteps(step.steps, depth + 1);
    if (!step.error && !inner.length) return [];
    return [`${'  '.repeat(depth)}- ${step.title}${step.subtitle ? ` (${step.subtitle})` : ''}`, ...inner];
  });
}

const block = (title: string, language: string, text: string | undefined) =>
  text ? [`## ${title}`, '', `\`\`\`${language}`, plain(text).trimEnd(), '```', ''] : [];

export function promptFor(test: Test, result: Result): string {
  const steps = failingSteps(result.steps);
  return [
    '# A test fails',
    '',
    'Explain why, with the evidence below, and fix the cause. Do not weaken the test.',
    '',
    `- Test: ${fullTitle(test)}`,
    `- File: ${test.file}:${test.line}`,
    ...(test.project ? [`- Project: ${test.project}`] : []),
    `- Result: ${result.status} after ${duration(result.duration)}, attempt ${result.retry + 1}`,
    '',
    ...(steps.length ? ['## Steps that failed', '', ...steps, ''] : []),
    ...result.errors.flatMap((error, at) => {
      const name = result.errors.length > 1 ? ` ${at + 1}` : '';
      return [
        ...block(`Error${name}`, '', [error.message, error.stack].filter(Boolean).join('\n')),
        ...block('Diff', 'diff', error.diff),
        ...block('Source', '', error.snippet),
        ...block('Page', 'yaml', error.errorContext),
      ];
    }),
    ...block('Output', '', result.output.map(({ text }) => text).join('')),
  ].join('\n');
}
