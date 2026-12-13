import { errorKind, errorMessage } from "../ipc/contract";

function numberIn(message: string): string | undefined {
  return message.match(/\d+/g)?.at(-1);
}

export function recoveryWordsMessage(failure: unknown, unopened = "this Rentbook"): string {
  const message = errorMessage(failure);
  switch (errorKind(failure)) {
    case "WrongRecoveryKey":
      return `These are real recovery words, but they do not open ${unopened}. Check that they are the words you saved for it.`;
    case "WrongWordCount": {
      const count = numberIn(message);
      return `The recovery key is exactly 24 words${count ? `; you typed ${count}` : ""}. Type all 24, in order, separated by spaces.`;
    }
    case "UnknownRecoveryWord": {
      const position = numberIn(message);
      return position
        ? `Word ${position} is not a recovery word. Check its spelling against your saved copy.`
        : "One of the words is not a recovery word. Check the spelling against your saved copy.";
    }
    case "BadRecoveryChecksum":
      return "Every word is a real recovery word, but together they do not form a valid key. Check for a misspelled or swapped word.";
    default:
      return message;
  }
}
