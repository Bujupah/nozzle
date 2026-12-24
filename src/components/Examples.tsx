import type { Example } from "@/lib/examples";

/** Things to start from, each shown as the part it makes. */
export function Examples({
  examples,
  onChoose,
}: {
  examples: Example[];
  onChoose: (prompt: string) => void;
}) {
  return (
    <ul className="grid grid-cols-4 gap-3" aria-label="Examples">
      {examples.map(({ name, prompt, picture }) => (
        <li key={name}>
          <button
            type="button"
            title={prompt}
            onClick={() => onChoose(prompt)}
            className="group flex w-full flex-col items-center gap-1 rounded-2xl bg-card/70 px-2 pt-2 pb-2.5 outline-none transition-[background-color,box-shadow] duration-150 hover:bg-card hover:shadow-panel focus-visible:ring-3 focus-visible:ring-ring"
          >
            <img
              src={picture}
              alt=""
              className="h-22 w-full object-contain transition-transform duration-200 ease-out group-hover:-translate-y-1"
            />
            <span className="text-[13px] leading-tight font-medium">{name}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
