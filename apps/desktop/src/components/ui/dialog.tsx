import * as Dialog from '@radix-ui/react-dialog'
import type { ComponentProps } from 'react'

export function DialogContent(props: ComponentProps<typeof Dialog.Content>) {
  return <Dialog.Portal>
    <Dialog.Overlay className="dialog-overlay" />
    <Dialog.Content className="dialog-content" {...props} />
  </Dialog.Portal>
}
