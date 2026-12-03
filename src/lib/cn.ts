import { clsx, type ClassValue } from "clsx";
import { extendTailwindMerge } from "tailwind-merge";

const merge = extendTailwindMerge({ extend: { theme: { text: ["caption", "label", "body", "emphasis", "title", "page"] } } });

export function cn(...inputs: ClassValue[]) {
  return merge(clsx(inputs));
}
