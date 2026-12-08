import { useAppStore } from '../store/useAppStore'
import type { Category } from '../types/opendefaults'
import { Button } from './ui/button'

const categories: Category[] = ['All', 'Code', 'Media', 'Documents', 'Archives']
export function CategoryTabs() {
  const selected = useAppStore((state) => state.categoryFilter)
  const select = useAppStore((state) => state.setCategoryFilter)
  return <div className="category-tabs" role="group" aria-label="File type categories">
    {categories.map((category) => <Button variant="ghost" className="category-tab" key={category}
      aria-pressed={selected === category} onClick={() => select(category)}>{category}</Button>)}
  </div>
}
