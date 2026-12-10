import type { KeyboardEvent } from 'react'
import { useAppStore } from '../store/useAppStore'
import type { AssociationFilter, Category } from '../types/opendefaults'
import { Button } from './ui/button'

// Roving-tabindex tablist: arrows/Home/End move focus and selection.
export function TabList<T extends string>({ label, items, selected, onSelect }: {
  label: string
  items: readonly { value: T; label: string }[]
  selected: T
  onSelect: (value: T) => void
}) {
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const last = items.length - 1
    const current = items.findIndex((item) => item.value === selected)
    const next = { ArrowRight: current === last ? 0 : current + 1, ArrowLeft: current ? current - 1 : last, Home: 0, End: last }[event.key]
    if (next === undefined) return
    event.preventDefault()
    onSelect(items[next].value)
    event.currentTarget.querySelectorAll<HTMLElement>('[role=tab]')[next]?.focus()
  }
  return <div className="category-tabs" role="tablist" aria-label={label} onKeyDown={onKeyDown}>
    {items.map((item) => <Button variant="ghost" className="category-tab" key={item.value} role="tab"
      aria-selected={selected === item.value} tabIndex={selected === item.value ? 0 : -1}
      onClick={() => onSelect(item.value)}>{item.label}</Button>)}
  </div>
}

const categories = (['All', 'Code', 'Media', 'Documents', 'Archives'] as Category[]).map((value) => ({ value, label: value }))
export function CategoryTabs() {
  const selected = useAppStore((state) => state.categoryFilter)
  const setCategory = useAppStore((state) => state.setCategoryFilter)
  return <TabList label="File type categories" items={categories} selected={selected} onSelect={setCategory} />
}

const filters: { value: AssociationFilter; label: string }[] = [
  { value: 'all', label: 'All' }, { value: 'no-default', label: 'No default' }, { value: 'issues', label: 'Has issues' },
]
export function AssociationFilterTabs() {
  const selected = useAppStore((state) => state.associationFilter)
  const setFilter = useAppStore((state) => state.setAssociationFilter)
  return <TabList label="Association status" items={filters} selected={selected} onSelect={setFilter} />
}
