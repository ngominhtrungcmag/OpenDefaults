import { cva, type VariantProps } from 'class-variance-authority'
import { clsx } from 'clsx'
import type { ComponentProps } from 'react'

const buttonVariants = cva('button', {
  variants: { variant: { outline: '', primary: 'button-primary', ghost: 'button-ghost' } },
  defaultVariants: { variant: 'outline' },
})

export function Button({ className, variant, type = 'button', ...props }: ComponentProps<'button'> & VariantProps<typeof buttonVariants>) {
  return <button type={type} className={clsx(buttonVariants({ variant }), className)} {...props} />
}
