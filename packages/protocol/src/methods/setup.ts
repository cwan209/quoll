import { z } from 'zod';
import { USER_ONLY } from '../permissions.ts';
import { AgentProgramSchema, AgentProgramStateSchema } from './agents.ts';
import { defineMethods, method } from './define.ts';

const FolderSchema = z.object({
  path: z.string(),
  /** Repositories in it, itself included when it is one. */
  repos: z.number().int().nonnegative(),
});

export const SetupSchema = z.object({
  /** Someone opens Quoll here for the first time and has not been through the page yet. */
  needed: z.boolean(),
  /** The folder the repositories are in; null: none was set. */
  workspace: FolderSchema.nullable(),
  /** It was set when Quoll was installed or started, so it cannot be chosen here. */
  fixed: z.boolean(),
  /** Folders it may be, the fullest first; only while none is set. */
  folders: z.array(FolderSchema),
  /** As `agents.list` says it. */
  programs: z.array(AgentProgramStateSchema),
  /** The programs the chat can run on: with none of them signed in, Quoll cannot start. */
  chat: z.array(AgentProgramSchema),
  /** The GitHub command line, which opens PRs. */
  github: AgentProgramStateSchema.shape.state,
  /** Another folder was chosen than the daemon works in: it takes it when it starts again. */
  restart: z.boolean(),
});
export type Setup = z.infer<typeof SetupSchema>;

/** The page a person sees when they open Quoll for the first time, since 1.122. */
export const setupMethods = defineMethods('setup', {
  get: method({
    summary:
      'What is still missing before Quoll can work on this computer: a program for its agents, the GitHub command line, the folder your repositories are in.',
    params: z.object({}),
    result: SetupSchema,
    mutates: false,
    perm: USER_ONLY,
    cli: { examples: ['capi setup get'] },
  }),

  choose: method({
    summary:
      'Choose the folder your repositories are in. Quoll and its agents may then work in it. Restart the daemon when the answer says so.',
    params: z.object({ workspace: z.string().min(1) }),
    result: SetupSchema,
    mutates: true,
    perm: USER_ONLY,
    cli: { positional: ['workspace'], examples: ['capi setup choose ~/repos'] },
  }),
});
