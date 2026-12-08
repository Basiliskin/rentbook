export const SUPPORTED_CURRENCIES = ["ILS", "USD", "EUR"] as const;
export type Currency = (typeof SUPPORTED_CURRENCIES)[number];

export type SessionStatus =
  | "needsSetup"
  | "pendingSetup"
  | "locked"
  | "recovered"
  | "unlocked";

export const ERROR_KINDS = [
  "WrongPassword",
  "WrongRecoveryKey",
  "WrongWordCount",
  "UnknownRecoveryWord",
  "BadRecoveryChecksum",
  "EmptyPassword",
  "AlreadySetUp",
  "NotSetUp",
  "NotConfirmed",
  "LeftoverDatabase",
  "MissingDatabase",
  "DamagedVault",
  "SchemaTooNew",
  "Storage",
  "Locked",
  "WrongState",
  "InvalidCurrency",
  "Internal",
] as const;
export type ErrorKind = (typeof ERROR_KINDS)[number];

export interface CommandError {
  kind: ErrorKind;
  message: string;
}

type NoArgs = Record<never, never>;

// Argument keys are camelCase: Tauri 2 renames snake_case Rust parameters by default.
export interface Commands {
  session_state: { args: NoArgs; result: SessionStatus };
  begin_setup: { args: { currency: Currency; password: string }; result: string[] };
  confirm_setup: { args: { typedWords: string }; result: void };
  unlock_with_password: { args: { password: string }; result: void };
  recover_with_words: { args: { words: string }; result: void };
  set_new_password: { args: { newPassword: string }; result: void };
  lock: { args: NoArgs; result: void };
  record_activity: { args: NoArgs; result: void };
}

export type CommandName = keyof Commands;
export type CommandArgs<C extends CommandName> = Commands[C]["args"];
export type CommandResult<C extends CommandName> = Commands[C]["result"];

export const COMMAND_ARG_KEYS: {
  [C in CommandName]: readonly (keyof CommandArgs<C>)[];
} = {
  session_state: [],
  begin_setup: ["currency", "password"],
  confirm_setup: ["typedWords"],
  unlock_with_password: ["password"],
  recover_with_words: ["words"],
  set_new_password: ["newPassword"],
  lock: [],
  record_activity: [],
};

export function isCommandError(value: unknown): value is CommandError {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const { kind, message } = value as Record<string, unknown>;
  return (
    typeof message === "string" &&
    (ERROR_KINDS as readonly unknown[]).includes(kind)
  );
}

export function errorKind(error: unknown): ErrorKind {
  return isCommandError(error) ? error.kind : "Internal";
}

export function errorMessage(error: unknown): string {
  return isCommandError(error)
    ? error.message
    : "the request could not be completed";
}
