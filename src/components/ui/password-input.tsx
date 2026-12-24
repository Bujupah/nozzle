import {
  PasswordInput as PasswordRoot,
  PasswordInputControl,
  PasswordInputToggle,
} from "@ui-sdk/react/password-input";
import { Eye, EyeOff } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "cn";

/** A key field that can be shown, and is cleared from the page after it is saved. */
export function PasswordField({
  value,
  onChange,
  placeholder,
  id,
}: {
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  id?: string;
}) {
  return (
    <PasswordRoot
      value={value}
      onValueChange={onChange}
      className="flex h-8 items-center rounded-lg border border-input bg-transparent pr-1 focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/50"
    >
      <PasswordInputControl
        id={id}
        placeholder={placeholder}
        className="h-full min-w-0 flex-1 bg-transparent px-2.5 text-sm outline-none"
      />
      <PasswordInputToggle
        aria-label="Show key"
        className="grid size-6 place-items-center rounded-md text-muted-foreground hover:bg-muted"
      >
        <Eye className="size-3.5 [[aria-pressed=true]_&]:hidden" />
        <EyeOff className="hidden size-3.5 [[aria-pressed=true]_&]:block" />
      </PasswordInputToggle>
    </PasswordRoot>
  );
}

export function Field({
  label,
  children,
  className,
}: {
  label: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <label className={cn("flex flex-col gap-1 text-[13px]", className)}>
      <span className="text-muted-foreground">{label}</span>
      {children}
    </label>
  );
}
