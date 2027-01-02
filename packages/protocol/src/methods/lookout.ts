import { z } from 'zod';
import { LookoutSchema, SightingSchema } from '../entities/lookout.ts';
import { IdRefSchema } from '../ids.ts';
import { READ_ANY, USER_ONLY, type PermRule } from '../permissions.ts';
import { defineMethods, method } from './define.ts';

/** Agents at work on a task start nothing that goes on for good. */
const PERSON_AND_QUOLL: PermRule = { user: 'any', captain: 'any' };

const NameSchema = z.string().trim().min(1).max(60);
const UrlSchema = z.url({ protocol: /^https?$/ }).max(2000);
/** The whole path of a program. Not a command line: no shell reads it. */
const ScriptSchema = z.string().trim().min(1).max(1000);
const RuleSchema = z.string().trim().min(1).max(1000);
const ThenSchema = z.string().trim().min(1).max(4000);
const IntervalSchema = z.int().min(60).max(86_400);
const OneSchema = z.object({ lookout: LookoutSchema });

/**
 * Lookouts, since 1.118: pages watched for the person for good. Not `watch.*`, which routes what
 * sources report to tasks.
 */
export const lookoutMethods = defineMethods('lookout', {
  add: method({
    summary:
      'Keep an eye on a web page for the person, on what a script of theirs prints, or on what a job of theirs reports, from now on. It is on at once; lookout look says what it sees. ' +
      'The script (--script, its whole path, executable) prints one line for each thing that goes on now: its number first, then title, state, priority, start, address. ' +
      'Nothing going on: the one line NONE. Anything that went wrong, an expired sign-in too: a reason on stderr and an exit code other than 0. It has 60 seconds and only reads. ' +
      'Run with a number as its argument, it may print all it knows about that one. ' +
      'With --reported, a cron job or any other program hands it in by itself (capi lookout report), about every --interval-sec. ' +
      'With --then, an agent starts on a task of its own for each new thing: the script alone decides what is one, no model is asked, so it prints only what something has to be done about. ' +
      'What went on before it was turned on starts nothing (capi lookout fire does). With --then and no source, only capi lookout fire sets it off.',
    params: z.object({
      name: NameSchema,
      /** The person's own words. */
      asked: z.string().trim().min(1).max(2000),
      /** Required without `script` and `reported`; with one of them, the page that the person opens. */
      url: UrlSchema.optional(),
      /** 1.120. */
      script: ScriptSchema.optional(),
      /** 1.121. */
      reported: z.boolean().optional(),
      callWhen: RuleSchema,
      /** 1.123. */
      then: ThenSchema.optional(),
      repo: z.string().min(1).optional(),
      intervalSec: IntervalSchema.optional(),
    }),
    result: OneSchema,
    mutates: true,
    perm: PERSON_AND_QUOLL,
    cli: {
      examples: [
        'capi lookout add --name "Incidents" --asked "Watch the incident page" --url https://status.example.com --call-when "customers cannot use it, or it lasts over 10 minutes; never for staging"',
        'capi lookout add --name "Incidents" --asked "Watch our incidents" --script ~/bin/incidents --call-when "customers cannot use it"',
        'capi lookout add --name "Incidents" --asked "Triage our incidents" --script ~/bin/incidents --call-when "a new P1 of our team" --then "Find the cause and say what to do"',
        'capi lookout add --name "Backups" --asked "Watch my backups" --reported --interval-sec 3600 --call-when "one failed twice"',
      ],
    },
  }),

  report: method({
    summary:
      'Hand in what goes on now, from a cron job or any other program, for a lookout added with --reported. All of it each time, one line for each thing: what tells it apart first (a number, a name), then what there is to know; indented lines below it say more. ' +
      'A thing that is left out is over. Nothing going on: the one line NONE. When the job could not find out, --failed with the reason. ' +
      'No report for one and a half times --interval-sec, or two failed ones in a row, and the person hears that it cannot see. While it is off, reports are taken and call nobody.',
    params: z.object({
      id: IdRefSchema,
      text: z.string().max(1_000_000).optional(),
      failed: z.string().trim().min(1).max(1000).optional(),
    }),
    result: OneSchema,
    mutates: true,
    perm: PERSON_AND_QUOLL,
    cli: {
      fileArgs: ['text'],
      positional: ['id'],
      examples: [
        'capi lookout report lo_4a1b --text-file now.txt',
        'capi lookout report lo_4a1b --failed "the sign-in ran out, sign in again"',
      ],
    },
  }),

  fire: method({
    summary:
      'Set off a lookout that has --then, from any program: one thing happened, and an agent starts on it. --key tells it from others (INC0012345), --text is all there is to know. ' +
      'The same key again starts nothing while its task goes on. Also for what went on before the lookout was turned on.',
    params: z.object({
      id: IdRefSchema,
      key: z.string().trim().min(1).max(80),
      text: z.string().trim().min(1).max(100_000).optional(),
    }),
    result: z.object({ sighting: SightingSchema }),
    mutates: true,
    perm: PERSON_AND_QUOLL,
    cli: {
      positional: ['id', 'key'],
      fileArgs: ['text'],
      examples: ['capi lookout fire lo_4a1b INC0012345 --text-file incident.txt'],
    },
  }),

  list: method({
    summary: 'The lookouts, each with the calls that still wait for the person.',
    params: z.object({}),
    result: z.object({
      items: z.array(z.object({ lookout: LookoutSchema, calling: z.array(SightingSchema) })),
    }),
    mutates: false,
    perm: READ_ANY,
    cli: { examples: ['capi lookout list'] },
  }),

  get: method({
    summary: 'One lookout and what it saw, newest first.',
    params: z.object({ id: IdRefSchema, limit: z.int().min(1).max(500).optional() }),
    result: z.object({ lookout: LookoutSchema, sightings: z.array(SightingSchema) }),
    mutates: false,
    perm: READ_ANY,
    cli: { positional: ['id'], examples: ['capi lookout get lo_4a1b'] },
  }),

  look: method({
    summary:
      'Look now, and say what was seen and whether it calls. Takes up to two minutes. With things that were over before it was turned on, it says what it would have done.',
    params: z.object({ id: IdRefSchema }),
    result: z.object({ lookout: LookoutSchema, sightings: z.array(SightingSchema) }),
    mutates: true,
    perm: PERSON_AND_QUOLL,
    cli: { positional: ['id'], examples: ['capi lookout look lo_4a1b'] },
  }),

  set: method({
    summary: 'Turn a lookout on or off, or change when it calls.',
    params: z.object({
      id: IdRefSchema,
      on: z.boolean().optional(),
      name: NameSchema.optional(),
      url: UrlSchema.optional(),
      script: ScriptSchema.optional(),
      callWhen: RuleSchema.optional(),
      /** 1.123. */
      then: ThenSchema.optional(),
      repo: z.string().min(1).optional(),
      intervalSec: IntervalSchema.optional(),
    }),
    result: OneSchema,
    mutates: true,
    perm: PERSON_AND_QUOLL,
    cli: {
      positional: ['id'],
      examples: [
        'capi lookout set lo_4a1b --no-on',
        'capi lookout set lo_4a1b --call-when "only when customers cannot pay"',
      ],
    },
  }),

  teach: method({
    summary: 'Say that things like this one should call the person, or should not.',
    params: z.object({ sighting: IdRefSchema, as: z.enum(['call', 'quiet']) }),
    result: z.object({ sighting: SightingSchema }),
    mutates: true,
    perm: PERSON_AND_QUOLL,
    cli: {
      positional: ['sighting', 'as'],
      examples: ['capi lookout teach si_4a1b quiet'],
    },
  }),

  signIn: method({
    summary:
      "Open the page in a window of Quoll's browser, for the person to sign in. It goes on looking when the window is closed.",
    params: z.object({ id: IdRefSchema }),
    result: OneSchema,
    mutates: true,
    perm: USER_ONLY,
    cli: {
      path: ['lookout', 'sign-in'],
      positional: ['id'],
      examples: ['capi lookout sign-in lo_4a1b'],
    },
  }),

  remove: method({
    summary: 'Delete a lookout, what it saw, and its sign-in.',
    params: z.object({ id: IdRefSchema }),
    result: z.object({ id: z.string() }),
    mutates: true,
    destructive: true,
    perm: PERSON_AND_QUOLL,
    cli: { positional: ['id'], examples: ['capi lookout remove lo_4a1b --yes'] },
  }),
});
