import { Activity, House, Trash2, Shield, FileText, Package, GitBranch, Settings, Zap, Lock } from 'lucide-vue-next'
import type { View } from '../stores/app'

export const MODULE_ICON: Record<View, unknown> = {
  home: House, cleaner: Trash2, shield: Shield, pdf: FileText, release: Package, workspace: GitBranch, settings: Settings, resources: Activity,
}
export { Zap, Lock }
