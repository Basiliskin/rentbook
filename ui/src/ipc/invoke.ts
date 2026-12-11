import { invoke } from "@tauri-apps/api/core";
import {
  isCommandError,
  type AttachDocumentHeaders,
  type CommandArgs,
  type CommandError,
  type CommandName,
  type CommandResult,
} from "./contract";

type ArgsParam<C extends CommandName> = keyof CommandArgs<C> extends never
  ? []
  : [CommandArgs<C>];

export type Call = <C extends CommandName>(
  command: C,
  ...args: ArgsParam<C>
) => Promise<CommandResult<C>>;

export const call: Call = async (command, ...args) => {
  try {
    return await invoke(command, args[0]);
  } catch (error) {
    throw toCommandError(error);
  }
};

export type RawCall = (
  command: "attach_document",
  bytes: Uint8Array,
  headers: AttachDocumentHeaders,
) => Promise<CommandResult<"attach_document">>;

export const callRaw: RawCall = async (command, bytes, headers) => {
  try {
    return await invoke(command, bytes, { headers: { ...headers } });
  } catch (error) {
    throw toCommandError(error);
  }
};

function toCommandError(error: unknown): CommandError {
  if (isCommandError(error)) {
    return error;
  }
  return { kind: "Internal", message: "the request could not be completed" };
}
