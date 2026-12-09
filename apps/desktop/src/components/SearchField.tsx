import { Search, X } from 'lucide-react'
import { useRef } from 'react'
import { useAppStore } from '../store/useAppStore'
import { Button } from './ui/button'

export function SearchField({ label }: { label: string }) {
  const query = useAppStore((state) => state.searchQuery)
  const setQuery = useAppStore((state) => state.setSearchQuery)
  const input = useRef<HTMLInputElement>(null)
  return <div className="search-field">
    <Search size={16} aria-hidden="true" />
    <input ref={input} type="search" aria-label={label} placeholder={label.length > 26 ? 'Search…' : label} value={query}
      onChange={(event) => setQuery(event.target.value)} />
    {query && <Button variant="ghost" className="icon-button" aria-label="Clear search"
      onClick={() => {
        input.current?.focus()
        setQuery('')
      }}><X size={16} aria-hidden="true" /></Button>}
  </div>
}
