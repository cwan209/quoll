// For a red hourly run on main: which tests fail for the first time, and which PRs landed since the run
// before. CI's `hourly-report` job puts it into the issue labelled `ci-hourly`.
//
//   GREEN=<sha> SHA=<sha> RUN_ID=<run> ISSUE=<number or empty> node scripts/red-main.ts
//
// On 12/26 main was red for six hours because of several PRs. The issue only named the jobs and all
// commits since the last green run, so new faults looked like the first one.
import { execFileSync } from 'node:child_process';
import {
  before,
  commits,
  failedJobs,
  failures,
  type Job,
  report,
  suspects,
} from './red-main-plan.ts';

const { GREEN = '', SHA = '', RUN_ID = '', ISSUE = '', GITHUB_REPOSITORY = '' } = process.env;
const OUTPUT = { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 } as const;
const run = (program: string, args: string[]): string => execFileSync(program, args, OUTPUT);
const gh = (path: string): string => run('gh', ['api', `repos/${GITHUB_REPOSITORY}/${path}`]);
const get = (path: string): unknown => JSON.parse(gh(path));

/** Tests colour their lines. A newer gh prints such a log only with the flag, an older one lacks it. */
function logOf(job: Job): string {
  const path = `repos/${GITHUB_REPOSITORY}/actions/jobs/${job.id}/logs`;
  let refused: unknown;
  for (const flags of [['--allow-escape-sequences'], []])
    try {
      return execFileSync('gh', ['api', ...flags, path], { ...OUTPUT, stdio: 'pipe' });
    } catch (e) {
      refused = e;
    }
  process.stderr.write(`no log of ${job.name}: ${String(refused)}\n`);
  return '';
}

const failed = [
  ...new Set(
    failedJobs(get(`actions/runs/${RUN_ID}/jobs?per_page=100`)).flatMap((job) =>
      failures(job.name, logOf(job)),
    ),
  ),
];
const posts = ISSUE
  ? [get(`issues/${ISSUE}`), get(`issues/${ISSUE}/comments?per_page=100`)].flat()
  : [];
const { sha, failed: known } = before(posts);
const from = sha ?? GREEN;
// Without renames: looking for them would fetch the files' contents.
const landed = from
  ? run('git', ['log', '--name-only', '--no-renames', '--format=%x00%s', `${from}..${SHA}`])
  : '';
const branchOf = (pr: string): string =>
  run('gh', ['api', `repos/${GITHUB_REPOSITORY}/pulls/${pr}`, '--jq', '.head.ref']).trim();
const fresh = failed.filter((f) => !known.has(f));
process.stdout.write(report(failed, known, suspects(commits(landed), fresh), branchOf));
