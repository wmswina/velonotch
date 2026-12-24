import React from 'react';
import { AlertTriangle, RefreshCw } from 'lucide-react';

interface State {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends React.Component<{ children: React.ReactNode }, State> {
  state: State = { hasError: false, message: '' };

  static getDerivedStateFromError(error: Error): State {
    return { hasError: true, message: error.message || 'Unexpected rendering error.' };
  }

  render() {
    if (this.state.hasError) {
      return (
        <div className="flex h-full w-full items-center justify-center bg-obsidian-950 p-8 text-slate-100">
          <div className="glass-panel max-w-md rounded-2xl p-6 text-center">
            <AlertTriangle className="mx-auto mb-3 h-10 w-10 text-amber-400" />
            <h2 className="text-lg font-semibold">Renderer Recovery Needed</h2>
            <p className="mt-2 text-sm text-slate-400">{this.state.message}</p>
            <button
              onClick={() => this.setState({ hasError: false, message: '' })}
              className="mt-5 inline-flex items-center gap-2 rounded-xl bg-sky-500/20 px-4 py-2 text-sm font-medium text-sky-300 ring-1 ring-sky-400/40 hover:bg-sky-500/30"
            >
              <RefreshCw className="h-4 w-4" />
              Reload Studio View
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
