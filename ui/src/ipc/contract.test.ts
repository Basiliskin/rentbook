import { expect, test } from "vitest";
import libRs from "../../../src-tauri/src/lib.rs?raw";
import errorRs from "../../../src-tauri/src/error.rs?raw";
import sessionRs from "../../../src-tauri/src/session.rs?raw";
import countriesRs from "../../../src-tauri/src/countries.rs?raw";
import expensesRs from "../../../src-tauri/src/commands/expenses.rs?raw";
import {
  COMMAND_ARG_KEYS,
  ERROR_KINDS,
  EXPENSE_CATEGORIES,
  SUPPORTED_CURRENCIES,
} from "./contract";
import { SUPPORTED_COUNTRIES } from "./countries";

const commandSources = Object.values(
  import.meta.glob<string>("../../../src-tauri/src/commands/*.rs", {
    query: "?raw",
    import: "default",
    eager: true,
  }),
);

const snakeToCamel = (name: string) =>
  name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

function registeredCommands(): string[] {
  const handler = libRs.match(/generate_handler!\[([\s\S]*?)\]/);
  if (!handler) throw new Error("generate_handler! not found in lib.rs");
  return [...handler[1].matchAll(/commands::\w+::(\w+)/g)].map((m) => m[1]);
}

function rustArgKeys(command: string): string[] {
  const source = commandSources.find((text) =>
    new RegExp(`pub (async )?fn ${command}\\(`).test(text),
  );
  if (!source) throw new Error(`no #[tauri::command] fn ${command}`);
  const params = source.match(new RegExp(`fn ${command}\\(([\\s\\S]*?)\\)\\s*->`));
  if (!params) throw new Error(`cannot read parameters of ${command}`);
  return [...params[1].matchAll(/(\w+):\s*([^,]+)/g)]
    .filter(([, , type]) => !/^(State<|Request<|AppHandle$)/.test(type.trim()))
    .map(([, name]) => snakeToCamel(name));
}

test("every command in contract.ts is registered in lib.rs, and only those", () => {
  expect(Object.keys(COMMAND_ARG_KEYS).sort()).toEqual(registeredCommands().sort());
});

test("argument keys match the Rust parameter names as Tauri 2 camelCases them", () => {
  for (const [command, keys] of Object.entries(COMMAND_ARG_KEYS)) {
    expect([...keys].sort(), command).toEqual(rustArgKeys(command).sort());
  }
});

test("error kinds match the ErrorKind enum in error.rs", () => {
  const body = errorRs.match(/pub enum ErrorKind \{([\s\S]*?)\}/);
  if (!body) throw new Error("ErrorKind not found in error.rs");
  const variants = [...body[1].matchAll(/(\w+),/g)].map((m) => m[1]);
  expect([...ERROR_KINDS]).toEqual(variants);
});

test("currencies match SUPPORTED_CURRENCIES in session.rs", () => {
  const list = sessionRs.match(/SUPPORTED_CURRENCIES: \[&str; \d+\] = \[([^\]]*)\]/);
  if (!list) throw new Error("SUPPORTED_CURRENCIES not found in session.rs");
  const codes = [...list[1].matchAll(/"(\w+)"/g)].map((m) => m[1]);
  expect([...SUPPORTED_CURRENCIES]).toEqual(codes);
});

test("countries match SUPPORTED_COUNTRIES in countries.rs", () => {
  const list = countriesRs.match(/SUPPORTED_COUNTRIES: \[&str; \d+\] = \[([^\]]*)\]/);
  if (!list) throw new Error("SUPPORTED_COUNTRIES not found in countries.rs");
  const codes = [...list[1].matchAll(/"(\w+)"/g)].map((m) => m[1]);
  expect(codes.length).toBeGreaterThan(0);
  expect(SUPPORTED_COUNTRIES.map((country) => country.code)).toEqual(codes);
});

test("expense categories match EXPENSE_CATEGORIES in commands/expenses.rs, in order", () => {
  const list = expensesRs.match(/EXPENSE_CATEGORIES: \[&str; (\d+)\] = \[([^\]]*)\]/);
  if (!list) throw new Error("EXPENSE_CATEGORIES not found in commands/expenses.rs");
  const names = [...list[2].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  expect(names.length).toBe(Number(list[1]));
  expect([...EXPENSE_CATEGORIES]).toEqual(names);
});
