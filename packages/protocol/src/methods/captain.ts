import { z } from 'zod';
import { PageParamsSchema, TimestampSchema, pageOf } from '../common.ts';
import { CaptainMessageSchema, CaptainModeSchema, CheckpointSchema } from '../entities/captain.ts';
import { RunSchema } from '../entities/run.ts';
import { IdRefSchema } from '../ids.ts';
import { USER_ONLY } from '../permissions.ts';
import { defineMethods, method } from './define.ts';

/** The person and Captain itself read the dock; other agents have no business in it. */
const DOCK_READERS = { user: 'any', captain: 'any' } as const;

export const captainMethods = defineMethods('captain', {
  status: method({
    summary: 'The Quoll run, if any, and whether it is in the dock or a terminal.',
    params: z.object({}),
    result: z.object({
      run: RunSchema.nullable(),
      mode: CaptainModeSchema,
      /** Inputs written to Captain whose turn has not ended yet. */
      pendingTurns: z.int().nonnegative(),
      lastCheckpointAt: TimestampSchema.nullable(),
    }),
    mutates: false,
    perm: { user: 'any', captain: 'any', leader: 'any', worker: 'any', verifier: 'any' },
    cli: { examples: ['capi captain status --json'] },
  }),

  send: method({
    summary:
      "Talk to Quoll from the dock. Starts Quoll (or resumes its session) if it isn't running.",
    params: z.object({ text: z.string().min(1).max(100_000) }),
    result: z.object({
      turnId: z.string(),
      runId: RunSchema.shape.id,
      outcome: z.enum(['delivered', 'queued', 'asked_user']),
    }),
    mutates: true,
    // Agents reach Captain through asks and run events, which the daemon tags `agent` (§11).
    perm: USER_ONLY,
    cli: {
      positional: ['text'],
      fileArgs: ['text'],
      examples: ['capi captain send "what is blocked right now?"'],
    },
  }),

  /** 1.97. */
  ran: method({
    summary:
      'Tell Quoll how a command from its message ended that the person ran, with its output. It goes on by itself; the output is data, not their words.',
    params: z.object({
      command: z.string().min(1).max(20_000),
      /** Left out when the person stopped it, or a signal ended it. */
      exitCode: z.int().optional(),
      /** What the terminal showed, cut by the caller, who says in it what is left out. */
      output: z.string().max(30_000),
    }),
    result: z.object({ outcome: z.enum(['delivered', 'queued', 'asked_user']) }),
    mutates: true,
    perm: USER_ONLY,
    cli: {
      positional: ['command'],
      fileArgs: ['output'],
      examples: ['capi captain ran "git push" --exit-code 0 --output "Everything up-to-date"'],
    },
  }),

  /** 1.37. */
  recall: method({
    summary:
      "Take back the person's newest message Quoll has not answered. Its text comes back to edit and resend.",
    params: z.object({
      /** The message meant: refused when a newer one took its place. */
      text: z.string().min(1).max(100_000).optional(),
    }),
    result: z.object({
      /** Its row in the history; null when it was still waiting and never got one. */
      messageId: CaptainMessageSchema.shape.id.nullable(),
      text: z.string(),
      /**
       * withdrawn: Captain does not see it. stopped: Captain had started on it, so its turn was
       * stopped, but it has read the message and what it already did stays done.
       */
      outcome: z.enum(['withdrawn', 'stopped']),
    }),
    mutates: true,
    perm: USER_ONLY,
    cli: { examples: ['capi captain recall --json'] },
  }),

  say: method({
    summary:
      'Quoll only: show the person a message in the dock. The way Quoll decides to interrupt them; everything else it does stays folded.',
    params: z.object({
      text: z.string().min(1).max(20_000),
      /**
       * 1.72.0: the text is the whole list of PRs that wait for the person. It takes the place of
       * the last one: an `event` row `pr-list <new message id> <old message id>` says which.
       */
      prList: z.boolean().optional(),
    }),
    result: z.object({ message: CaptainMessageSchema }),
    mutates: true,
    perm: { captain: 'own_run' },
    cli: {
      positional: ['text'],
      fileArgs: ['text'],
      examples: [
        'capi captain say "PR #12 is green and waiting for your review"',
        'capi captain say --pr-list "1. #12 login\\n2. #13 bookings, after #12"',
      ],
    },
  }),

  /** 1.63. */
  pr: method({
    summary:
      'Quoll only: do the one thing the person asked for on a PR (approve, merge, close, comment, label), without a task. Whether they asked for it is for Quoll to judge; when it cannot tell, it asks on a card. A merge waits for its checks and for the PR below it. The chat shows a line about it.',
    params: z.object({
      action: z.enum(['approve', 'merge', 'close', 'comment', 'label']),
      url: z.url({ protocol: /^https$/ }).max(500),
      /** Copied from the person's message or answer: which of them this rests on. */
      words: z.string().min(1).max(2000),
      /** The comment or the label, word for word as the person gave it. */
      text: z.string().min(1).max(20_000).optional(),
      /** 1.115: merge although its checks run or failed, or its task is not checked: the person knows. */
      anyway: z.boolean().optional(),
    }),
    result: z.object({
      url: z.string(),
      action: z.string(),
      /** The line the person sees in the chat. */
      said: z.string(),
      /** The message or card it rests on. */
      source: z.string(),
    }),
    mutates: true,
    perm: { captain: 'own_run' },
    cli: {
      positional: ['action', 'url'],
      examples: [
        `capi captain pr approve https://github.com/acme/app/pull/12 --words "12 looks good, approve it"`,
      ],
    },
  }),

  /** 1.88. */
  mergeWhenDone: method({
    summary:
      'Quoll only: keep that the person said to merge the PR of one task by itself when the task is done, with their own words. Whether they said so is for Quoll to judge. It ends with --off.',
    params: z.object({
      taskId: IdRefSchema,
      /** Copied from the person's message or answer to a card. */
      words: z.string().min(1).max(2000).optional(),
      /** Later words of theirs that look like "wait", and are about something else. */
      notAbout: z.string().min(1).max(2000).optional(),
      /** They want to be asked after all. */
      off: z.boolean().optional(),
    }),
    result: z.object({
      /** The top task: the PRs of its parts are merged too. */
      taskId: z.string(),
      on: z.boolean(),
      said: z.string(),
    }),
    mutates: true,
    perm: { captain: 'own_run' },
    cli: {
      path: ['captain', 'merge-when-done'],
      positional: ['taskId'],
      examples: [
        `capi captain merge-when-done t_1a2b --words "when it is done, merge it without asking me"`,
        'capi captain merge-when-done t_1a2b --off',
      ],
    },
  }),

  /** 1.68. */
  readPr: method({
    summary:
      "Quoll only: what a PR says and changes, read from GitHub now with the person's `gh` login: title, description, files, comments and, with --diff, the code. Long parts are cut, and say so. To answer a question about a PR; changes nothing.",
    params: z.object({
      url: z.url({ protocol: /^https$/ }).max(500),
      /** The changed lines too. */
      diff: z.boolean().optional(),
    }),
    result: z.object({
      url: z.string(),
      title: z.string(),
      /** `open`, `draft`, `merged` or `closed`. */
      state: z.string(),
      author: z.string(),
      base: z.string(),
      head: z.string(),
      body: z.string(),
      additions: z.number().int(),
      deletions: z.number().int(),
      /** How many files it changes; `files` may name fewer. */
      changedFiles: z.number().int(),
      files: z.array(
        z.object({
          path: z.string(),
          additions: z.number().int(),
          deletions: z.number().int(),
        }),
      ),
      /** Comments and reviews with words, oldest first. */
      comments: z.array(z.object({ author: z.string(), at: z.string(), body: z.string() })),
      diff: z.string().optional(),
      /** Which of `body`, `files`, `comments` and `diff` are not whole. */
      cut: z.array(z.string()),
    }),
    mutates: false,
    perm: { captain: 'own_run' },
    cli: {
      path: ['captain', 'read-pr'],
      positional: ['url'],
      examples: [
        'capi captain read-pr https://github.com/acme/app/pull/12',
        'capi captain read-pr https://github.com/acme/app/pull/12 --diff',
      ],
    },
  }),

  /** 1.100. */
  openPr: method({
    summary:
      'Quoll only: open a draft PR from a branch that is on origin already: one the person named, or pushed with Run just now. Pushes and merges nothing. Refused unless their own recent words, or their answer to a card naming the branch, ask for a PR.',
    params: z.object({
      branch: z.string().min(1).max(255),
      /** A repository of the workspace, as `capi repos` names it; left out when it is the workspace. */
      repo: z.string().min(1).max(500).optional(),
      /** Copied from the person's message or answer: which of them this rests on. */
      words: z.string().min(1).max(2000),
      title: z.string().min(1).max(256).optional(),
      body: z.string().max(60_000).optional(),
    }),
    result: z.object({
      url: z.string(),
      /** False: that branch had an open PR already, and this is it. */
      created: z.boolean(),
      branch: z.string(),
      base: z.string(),
    }),
    mutates: true,
    perm: { captain: 'own_run' },
    cli: {
      path: ['captain', 'open-pr'],
      positional: ['branch'],
      fileArgs: ['body'],
      examples: [
        `capi captain open-pr fix/login --repo app --words "I've pushed fix/login, raise the PR" --title "Fix the login redirect" --body "Keeps the page they came from."`,
      ],
    },
  }),

  /** 1.111. */
  readyPr: method({
    summary:
      'Quoll only: send an open PR out for review: push what the finished task of its branch has beyond it, and take it out of draft. Merges nothing and never forces. --words is what they said, kept with the task.',
    params: z.object({
      /** The PR's full URL. */
      url: z.string().min(1).max(500),
      /** Copied from the person's message or answer: which of them this rests on. */
      words: z.string().min(1).max(2000),
    }),
    result: z.object({
      url: z.string(),
      title: z.string(),
      /** false: it had all of its task's commits already, or goes out from no task's branch. */
      pushed: z.boolean(),
      /** false: it was no draft any more. */
      markedReady: z.boolean(),
    }),
    mutates: true,
    perm: { captain: 'own_run' },
    cli: {
      path: ['captain', 'ready-pr'],
      positional: ['url'],
      examples: [
        "capi captain ready-pr https://github.com/acme/app/pull/12 --words 'send 12 out for review'",
      ],
    },
  }),

  history: method({
    summary: 'Dock messages, oldest first. Pages go backwards: the cursor gives older messages.',
    params: PageParamsSchema,
    result: pageOf(CaptainMessageSchema),
    mutates: false,
    perm: DOCK_READERS,
    cli: { examples: ['capi captain history --limit 50 --json'] },
  }),

  /** 1.112. */
  find: method({
    summary:
      'Search the whole chat, also from before a checkpoint: the turns in which the person or Quoll wrote these words, oldest first, without tool calls.',
    params: z.object({ text: z.string().min(1).max(500) }),
    /** more: only the newest 500 messages with the words were looked at. */
    result: z.object({ items: z.array(CaptainMessageSchema), more: z.boolean() }),
    mutates: false,
    perm: DOCK_READERS,
    cli: { positional: ['text'], examples: ["capi captain find 'login by text message' --json"] },
  }),

  /** 1.112. */
  days: method({
    summary: 'The days with talk in the chat, oldest first, each with its first message.',
    params: z.object({}),
    result: z.object({
      items: z.array(
        z.object({
          /** YYYY-MM-DD in the daemon's time zone. */
          day: z.string(),
          id: CaptainMessageSchema.shape.id,
        }),
      ),
    }),
    mutates: false,
    perm: DOCK_READERS,
    cli: { examples: ['capi captain days --json'] },
  }),

  /** 1.112. */
  since: method({
    summary: 'The chat from one message on, that one first. `more`: newer ones follow.',
    params: z.object({
      id: CaptainMessageSchema.shape.id,
      limit: PageParamsSchema.shape.limit,
    }),
    result: z.object({ items: z.array(CaptainMessageSchema), more: z.boolean() }),
    mutates: false,
    perm: DOCK_READERS,
    cli: { positional: ['id'], examples: ['capi captain since m_01 --limit 50 --json'] },
  }),

  raw: method({
    summary: "Quoll's raw stream events from its run logs, newest last (the dock's escape hatch).",
    params: z.object({
      runId: RunSchema.shape.id.optional(),
      limit: z.int().min(1).max(2000).optional(),
    }),
    result: z.object({
      runId: RunSchema.shape.id.nullable(),
      /** Untrusted agent output (§10.5). */
      events: z.array(z.object({ line: z.int().nonnegative(), data: z.unknown() })),
      truncated: z.boolean(),
    }),
    mutates: false,
    perm: DOCK_READERS,
    cli: { examples: ['capi captain raw --limit 200 --json'] },
  }),

  terminal: method({
    summary:
      'Open Quoll in an interactive terminal (`on`), or return it to the dock. Same session either way.',
    params: z.object({ on: z.boolean() }),
    result: z.object({ run: RunSchema, mode: CaptainModeSchema }),
    mutates: true,
    perm: USER_ONLY,
    cli: { examples: ['capi captain terminal --on', 'capi captain terminal --no-on'] },
  }),

  checkpoint: method({
    summary:
      'Write a checkpoint: your note plus a digest of the tree, open asks and recent decisions. With rotate (default), this session ends after the current turn and a fresh one starts from it.',
    params: z.object({
      /** What matters now that the digest can't see: intentions, half-made plans, promises. */
      note: z.string().min(1).max(20_000),
      rotate: z.boolean().optional(),
    }),
    result: z.object({
      checkpoint: CheckpointSchema,
      /** Files written: the digest (markdown) and the task snapshot (§5.7). */
      files: z.array(z.string()),
      /** pending: after Captain's current turn. none: rotate was off or Captain isn't running. */
      rotation: z.enum(['none', 'pending', 'done']),
    }),
    mutates: true,
    perm: DOCK_READERS,
    cli: {
      examples: [
        `capi captain checkpoint --note "Auth refactor half done; waiting on Luke about token TTL" --json`,
      ],
    },
  }),

  prime: method({
    summary: 'The brief a fresh Quoll session starts from: the latest checkpoint, or nothing.',
    params: z.object({}),
    result: z.object({ text: z.string(), checkpointId: CheckpointSchema.shape.id.nullable() }),
    mutates: false,
    perm: DOCK_READERS,
    cli: { examples: ['capi captain prime --json'] },
  }),
});
