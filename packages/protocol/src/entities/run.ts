import { z } from 'zod';
import { TimestampSchema } from '../common.ts';
import { ConfidenceSchema, RoleSchema, RunPurposeSchema, RunStateSchema } from '../enums.ts';
import { RunIdSchema, TaskIdSchema, TrialIdSchema } from '../ids.ts';

/**
 * A run as clients see it (§5.3). Process details (pid, pgid, sid, pid_start, daemon_epoch) and
 * the run token stay inside the daemon: the token must never leave it, and pids are meaningless
 * to clients.
 */
export const RunSchema = z.object({
  id: RunIdSchema,
  /** null for the Captain run. */
  taskId: TaskIdSchema.nullable(),
  role: RoleSchema,
  /** Set when the role alone does not say what the run does (a plan check is a `verifier`); since 1.18. */
  purpose: RunPurposeSchema.nullable().optional(),
  /** The trial this run is one variant of (§21), and which; since 1.19. */
  trialId: TrialIdSchema.nullable().optional(),
  variant: z.int().positive().nullable().optional(),
  adapter: z.string(),
  model: z.string(),
  effort: z.string().nullable(),
  cwd: z.string(),
  sessionRef: z.string().nullable(),
  resumedFrom: RunIdSchema.nullable(),
  state: RunStateSchema,
  confidence: ConfidenceSchema,
  takenOver: z.boolean(),
  lastSignal: z.string().nullable(),
  lastSignalAt: TimestampSchema.nullable(),
  tokensIn: z.int().nonnegative(),
  tokensOut: z.int().nonnegative(),
  /** Client-side estimate for interactive runs, exact for headless (§8.3). */
  costUsd: z.number().nonnegative().nullable(),
  costIsEstimate: z.boolean(),
  ctxTokens: z.int().nonnegative().nullable(),
  ctxWindow: z.int().positive().nullable(),
  /** As reported by the agent; may be relative to its auto-compact threshold. */
  ctxPct: z.number().min(0).max(100).nullable(),
  diffStat: z.string().nullable(),
  exitCode: z.int().nullable(),
  createdAt: TimestampSchema,
  startedAt: TimestampSchema.nullable(),
  endedAt: TimestampSchema.nullable(),
  /**
   * What the agent itself last said over OSC 7501 (program status); absent until it says
   * something, and for agents that do not report. Since 1.27.
   */
  agentStatus: z.enum(['idle', 'working', 'blocked', 'done', 'error']).optional(),
  /** Why it is blocked; only means something while agentStatus is blocked. Since 1.27. */
  agentStatusKind: z.enum(['permission', 'question', 'auth']).optional(),
  /**
   * What it works on right now, told by the tools it uses; absent when they do not say, and after a
   * daemon restart until it uses the next one. `debugging`: a test failed and nothing was changed
   * since. `answering`: its turn began with the person's comments on the diff and it changed no code
   * since. Since 1.59, `answering` since 1.105.
   */
  activity: z.enum(['coding', 'testing', 'debugging', 'reading', 'answering']).optional(),
  /**
   * It only waits for its turn at something that one agent at a time can use (`capi turn`): `name`
   * is what, `runId` who has it, absent when that is no agent. Since 1.98. With `command` its turn is
   * over and a command it left in the background sleeps until something happens: `name` says what the
   * command is for, `runId` whose task it names. Since 1.104.
   */
  waitsFor: z
    .object({
      name: z.string(),
      runId: RunIdSchema.optional(),
      command: z.boolean().optional(),
    })
    .optional(),
});
export type Run = z.infer<typeof RunSchema>;

/** Summed run costs (§8.3), in USD. */
export const CostSumSchema = z.object({
  usd: z.number().nonnegative(),
  /** Part of usd is a client-side estimate (statusLine), not a billed figure. */
  isEstimate: z.boolean(),
  /** Agent sessions that reported a cost; a session resumed in several runs counts once. */
  sessions: z.int().nonnegative(),
});
export type CostSum = z.infer<typeof CostSumSchema>;
