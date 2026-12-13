export type SecretKind = "password" | "words";

interface SecretFieldsProps {
  name: string;
  legend: string;
  passwordLabel: string;
  kind: SecretKind;
  secret: string;
  disabled: boolean;
  onKindChange: (kind: SecretKind) => void;
  onSecretChange: (secret: string) => void;
}

export function SecretFields({
  name,
  legend,
  passwordLabel,
  kind,
  secret,
  disabled,
  onKindChange,
  onSecretChange,
}: SecretFieldsProps) {
  return (
    <>
      <fieldset className="secret-kind" disabled={disabled}>
        <legend>{legend}</legend>
        <label>
          <input type="radio" name={name} checked={kind === "password"} onChange={() => onKindChange("password")} />
          The password
        </label>
        <label>
          <input type="radio" name={name} checked={kind === "words"} onChange={() => onKindChange("words")} />
          The 24 recovery words
        </label>
      </fieldset>
      {kind === "password" ? (
        <label>
          {passwordLabel}
          <input
            type="password"
            autoComplete="current-password"
            value={secret}
            onChange={(event) => onSecretChange(event.target.value)}
            disabled={disabled}
          />
        </label>
      ) : (
        <label>
          Recovery words, in order, separated by spaces
          <textarea
            rows={4}
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            spellCheck={false}
            value={secret}
            onChange={(event) => onSecretChange(event.target.value)}
            disabled={disabled}
          />
        </label>
      )}
    </>
  );
}
