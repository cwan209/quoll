import { z } from 'zod';
import { TaskChoiceSchema } from '../entities/task.ts';
import { IdRefSchema, TaskIdSchema } from '../ids.ts';
import { READ_ANY } from '../permissions.ts';
import { defineMethods, method } from './define.ts';

/**
 * Read-only code methods (§19.2–19.4): what a task changed, and the files it sees. A path is
 * relative to the task's worktree (or the repository); `..`, absolute paths and links that lead
 * out of it are refused.
 */
export const RelPathSchema = z.string().min(1).max(4096);

/** 1 MB: §19.4 does not render bigger files by default. */
export const CODE_DEFAULT_MAX_BYTES = 1024 * 1024;
export const MaxBytesSchema = z
  .int()
  .positive()
  .max(8 * 1024 * 1024);

export const DiffFileStatusSchema = z.enum([
  'added',
  'modified',
  'deleted',
  'renamed',
  'copied',
  'typechange',
  /** In a live worktree and not added to git yet. */
  'untracked',
]);

export const DiffFileSchema = z.object({
  path: z.string(),
  /** The old name of a renamed or copied file. */
  oldPath: z.string().nullable(),
  status: DiffFileStatusSchema,
  /** null for a binary file: git only says it changed. */
  additions: z.int().nonnegative().nullable(),
  deletions: z.int().nonnegative().nullable(),
  binary: z.boolean(),
  /** `tree` view: the children whose merge commits changed this file (§19.3 per-file attribution). */
  tasks: z.array(TaskIdSchema),
});
export type DiffFile = z.infer<typeof DiffFileSchema>;

/**
 * How a task's diff is computed (§19.3):
 * - `worktree`: its live worktree (uncommitted and untracked included) against where its branch left its parent's;
 * - `branch`: its branch against its parent's branch (or the default branch for a top-level task);
 * - `merged`: the merge commit it left on its parent's branch;
 * - `tree`: a task with subtasks: its whole branch, each file marked with the children that changed it;
 * - `none`: it has never had a worktree, so there is nothing to show.
 */
export const DiffViewSchema = z.enum(['worktree', 'branch', 'merged', 'tree', 'none']);
export type DiffView = z.infer<typeof DiffViewSchema>;

export const PendingDiffSchema = z.object({
  taskId: TaskIdSchema,
  title: z.string(),
  view: DiffViewSchema,
  files: z.array(DiffFileSchema),
});

export const CodeDiffSchema = z.object({
  taskId: TaskIdSchema,
  view: DiffViewSchema,
  /** The revisions compared; `head` is `worktree` for the live working tree. */
  base: z.string().nullable(),
  head: z.string().nullable(),
  files: z.array(DiffFileSchema),
  /** `tree` view: children not on this branch yet, each with its own diff (§19.3 "含未合并"). */
  pending: z.array(PendingDiffSchema),
  /** Files two or more children changed (merged or pending): the merge order may matter. */
  overlaps: z.array(z.object({ path: z.string(), taskIds: z.array(TaskIdSchema) })),
  /** With `path`: that file's unified diff; null otherwise, and for a binary file. */
  patch: z.string().nullable(),
  /**
   * 1.114.0, with `patches`: each file's unified diff with the file's other lines. A binary file and
   * one that is too long are not in it: ask for the long one by its path.
   */
  patches: z.array(z.object({ path: z.string(), patch: z.string() })).optional(),
  /** 1.116.0: what the workers of this task and those below it decided by themselves, when any. */
  choices: z.array(TaskChoiceSchema).optional(),
  /** The patch was cut at `maxBytes`. */
  truncated: z.boolean(),
  /** Why the view is partial or empty, in a line. */
  note: z.string().nullable(),
});
export type CodeDiff = z.infer<typeof CodeDiffSchema>;

/** Where code.read/tree/search looked: a live worktree on disk, or a revision in git. */
export const CodeRootSchema = z.object({
  kind: z.enum(['worktree', 'revision']),
  /** The commit read for `revision`; null for a worktree. */
  rev: z.string().nullable(),
  taskId: TaskIdSchema.nullable(),
});

const TaskScope = {
  /** Default: the repository's default branch. */
  taskId: IdRefSchema.optional(),
};

/** 1.30.0: where a task's code is on disk, for an editor to open (`code.dir`). */
export const CodeDirKindSchema = z.enum([
  /** The task's live worktree: its own uncommitted work included. */
  'worktree',
  /** A tree without a repository (§15.2): its one plain directory. */
  'plain',
  /** The repository checkout: the task has no live worktree (not run yet, or cleaned up). */
  'repo',
]);

export const codeMethods = defineMethods('code', {
  diff: method({
    summary:
      "What a task changed: a live worktree, its branch, its merge commit, or a parent's whole tree with each file marked by subtask.",
    params: z.object({
      taskId: IdRefSchema,
      /** One file's patch, as listed in `files` (or in a pending child's). */
      path: RelPathSchema.optional(),
      maxBytes: MaxBytesSchema.optional(),
      /**
       * 1.113.0: `patch` with every line of the file, not only three around each change, so a reader
       * can unfold the rest. A file too long for `maxBytes` that way has the usual patch.
       */
      whole: z.boolean().optional(),
      /** 1.114.0: every file's patch in one answer (`patches`), for a page that shows them all. */
      patches: z.boolean().optional(),
    }),
    result: CodeDiffSchema,
    mutates: false,
    perm: READ_ANY,
    cli: {
      positional: ['taskId', 'path'],
      examples: ['capi code diff t_7f3a', 'capi code diff t_9c1d src/cache.ts'],
    },
  }),

  read: method({
    summary:
      'One file as a task sees it: from its live worktree, else from its branch; too big or binary comes back without content.',
    params: z.object({ ...TaskScope, path: RelPathSchema, maxBytes: MaxBytesSchema.optional() }),
    result: z.object({
      root: CodeRootSchema,
      path: z.string(),
      size: z.int().nonnegative(),
      binary: z.boolean(),
      /** Bigger than maxBytes (default 1 MB): not returned. */
      tooLarge: z.boolean(),
      content: z.string().nullable(),
    }),
    mutates: false,
    perm: READ_ANY,
    cli: {
      positional: ['path'],
      aliases: { task: 'taskId' },
      examples: ['capi code read src/cache.ts --task t_9c1d', 'capi code read README.md'],
    },
  }),

  tree: method({
    summary: 'The files a task sees (tracked and untracked, ignored files left out), sorted.',
    params: z.object({
      ...TaskScope,
      /** Only paths under this directory. */
      prefix: RelPathSchema.optional(),
    }),
    result: z.object({
      root: CodeRootSchema,
      files: z.array(z.string()),
      /** Cut at 20 000 entries. */
      truncated: z.boolean(),
    }),
    mutates: false,
    perm: READ_ANY,
    cli: {
      aliases: { task: 'taskId' },
      examples: ['capi code tree --task t_9c1d --prefix src'],
    },
  }),

  search: method({
    summary:
      'Search the files a task sees (git grep; ignored and binary files left out). Literal text unless regex.',
    params: z.object({
      ...TaskScope,
      query: z.string().min(1).max(1000),
      regex: z.boolean().optional(),
      ignoreCase: z.boolean().optional(),
      prefix: RelPathSchema.optional(),
      /** Default 200. */
      limit: z.int().positive().max(2000).optional(),
    }),
    result: z.object({
      root: CodeRootSchema,
      /** git grep for now: ripgrep (§19.1) would need the daemon to spawn another binary. `scan`: a plain directory without git (§15.2, 1.13.0). */
      engine: z.enum(['git-grep', 'scan']),
      items: z.array(z.object({ path: z.string(), line: z.int().positive(), text: z.string() })),
      truncated: z.boolean(),
    }),
    mutates: false,
    perm: READ_ANY,
    cli: {
      positional: ['query'],
      aliases: { task: 'taskId' },
      examples: ['capi code search "TODO" --task t_9c1d', 'capi code search "fn\\s+main" --regex'],
    },
  }),

  dir: method({
    summary:
      "The directory a task's code is in, for an editor: its live worktree, a no-repo tree's directory, else the repository checkout.",
    params: z.object({ ...TaskScope }),
    result: z.object({
      /** Absolute, on the daemon's machine. */
      path: z.string(),
      kind: CodeDirKindSchema,
      taskId: TaskIdSchema.nullable(),
      /** For `repo` with a task: why it is not the task's own worktree, in a line. */
      note: z.string().nullable(),
    }),
    mutates: false,
    perm: READ_ANY,
    cli: {
      positional: ['taskId'],
      examples: ['capi code dir t_9c1d', 'capi code dir'],
    },
  }),

  copy: method({
    summary:
      "A copy of a task's code, or of a pull request's, with its whole change uncommitted, to read in an editor; without a change, the directory code.dir names.",
    params: z.object({
      ...TaskScope,
      /** The URL of a pull request, instead of a task. */
      pr: z.url().max(500).optional(),
      /** With `pr`: the clone to make it from; else it is looked for in the workspace. */
      repo: z.string().min(1).max(4096).optional(),
    }),
    result: z.object({
      /** Absolute, on the daemon's machine. The task's own worktree is left alone. */
      path: z.string(),
      /** `copy`, or as in code.dir: the task changed nothing, or no copy could be made (`note`). */
      kind: z.enum(['copy', ...CodeDirKindSchema.options]),
      taskId: TaskIdSchema.nullable(),
      note: z.string().nullable(),
      /** Files that differ in the copy. */
      files: z.int().nonnegative(),
      /** Subtasks whose work is not in the copy yet. */
      pending: z.int().nonnegative(),
      /** An older copy of the same task, kept because the person edited it. */
      edited: z.string().nullable(),
    }),
    mutates: false,
    perm: { user: 'any', captain: 'any' },
    cli: {
      positional: ['taskId'],
      examples: ['capi code copy t_9c1d', 'capi code copy --pr https://github.com/acme/app/pull/7'],
    },
  }),
});
