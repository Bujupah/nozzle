/** The same drawing as `src-tauri/icons/nozzle.svg`: an N whose last leg is a nozzle. */
export function Logo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 512 512" className={className} aria-hidden>
      <rect width="512" height="512" rx="116" fill="#0b7a5a" />
      <path
        d="M156 338V156L330 284"
        fill="none"
        stroke="#fffdf6"
        strokeWidth="88"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        d="M330 112H382A20 20 0 0 1 402 132V314Q402 324 398 332L378 372Q372 384 360 384H352Q340 384 334 372L314 332Q310 324 310 314V132A20 20 0 0 1 330 112Z"
        fill="#ffc53d"
      />
      <path d="M134 420H356" stroke="#ff6a35" strokeWidth="44" strokeLinecap="round" />
    </svg>
  );
}
