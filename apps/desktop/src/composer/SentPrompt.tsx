import { phrase } from "../i18n/composer";
import { splitContext } from "./syntax";

export function SentPrompt({ text }: { text: string }) {
  const { message, context } = splitContext(text);
  return (
    <>
      <p>{message}</p>
      {context && (
        <details className="sent-context">
          <summary>{phrase.references()}</summary>
          <pre>{context}</pre>
        </details>
      )}
    </>
  );
}
