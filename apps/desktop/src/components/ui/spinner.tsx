import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"
import { cva, type VariantProps } from "class-variance-authority"

import { cn } from "~/lib/utils"

const spinnerVariants = cva("shrink-0 animate-spin motion-reduce:animate-none", {
  variants: {
    size: {
      sm: "size-3.5",
      default: "size-4",
      lg: "size-6"
    }
  },
  defaultVariants: {
    size: "default"
  }
})

type SpinnerProps = Omit<ComponentProps<"svg">, "class" | "size"> & {
  class?: string | undefined
} & VariantProps<typeof spinnerVariants>

export function Spinner(props: SpinnerProps) {
  const rest = omit(props, "class", "size")
  return (
    <svg
      {...rest}
      data-slot="spinner"
      xmlns="http://www.w3.org/2000/svg"
      width="24"
      height="24"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      class={cn(spinnerVariants({ size: props.size }), props.class)}
    >
      <path d="M21 12a9 9 0 1 1-6.219-8.56" />
    </svg>
  )
}

export { spinnerVariants, type SpinnerProps }
