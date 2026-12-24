// Popover：@ui-sdk/solid/popover 的 solid-ui（nova 主题）风格包装，copy-paste 落地
import { type ComponentProps } from "@solidjs/web"
import * as PopoverPrimitive from "@ui-sdk/solid/popover"
import { omit } from "solid-js"

import { cn } from "~/lib/utils"

type PopoverProps = ComponentProps<typeof PopoverPrimitive.Popover>
const Popover = (props: PopoverProps) => <PopoverPrimitive.Popover {...props} />

type PopoverTriggerProps = Omit<
  ComponentProps<typeof PopoverPrimitive.PopoverTrigger>,
  "class"
> & {
  class?: string
}
const PopoverTrigger = (props: PopoverTriggerProps) => (
  <PopoverPrimitive.PopoverTrigger data-slot="popover-trigger" {...props} />
)

type PopoverContentProps = Omit<
  ComponentProps<typeof PopoverPrimitive.PopoverContent>,
  "class"
> & {
  class?: string
}
const PopoverContent = (props: PopoverContentProps) => {
  const others = omit(props, "class", "children")
  return (
    <PopoverPrimitive.PopoverContent
      data-slot="popover-content"
      class={cn(
        "z-50 w-72 rounded-xl border border-border bg-popover p-4 text-popover-foreground shadow-md outline-hidden origin-(--transform-origin) data-ending-style:animate-out data-ending-style:fade-out-0 data-ending-style:zoom-out-95 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95",
        props.class
      )}
      {...others}
    >
      {props.children}
    </PopoverPrimitive.PopoverContent>
  )
}

type PopoverTitleProps = Omit<
  ComponentProps<typeof PopoverPrimitive.PopoverTitle>,
  "class"
> & {
  class?: string
}
const PopoverTitle = (props: PopoverTitleProps) => (
  <PopoverPrimitive.PopoverTitle
    data-slot="popover-title"
    class={cn("text-sm font-medium text-foreground", props.class)}
    {...omit(props, "class")}
  />
)

export { Popover, PopoverContent, PopoverTitle, PopoverTrigger }
