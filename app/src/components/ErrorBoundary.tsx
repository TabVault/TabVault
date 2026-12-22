// Catches render errors so a bad row can never leave a blank window.

import { Component, type ErrorInfo, type ReactNode } from 'react';

interface Props {
  children: ReactNode;
}

interface State {
  error: Error | null;
}

export default class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('TabVault UI error', error, info);
  }

  render() {
    if (this.state.error) {
      return (
        <div className="app-shell">
          <main className="main">
            <div className="empty" role="alert">
              <h3>TabVault hit an unexpected interface error</h3>
              <p>
                Your vault is safe on disk. Reload the interface to continue; if it happens again,
                the details below help diagnose it.
              </p>
              <pre
                style={{
                  maxWidth: 720,
                  maxHeight: 220,
                  overflow: 'auto',
                  whiteSpace: 'pre-wrap',
                  textAlign: 'left',
                  fontSize: 12,
                  padding: 12,
                  border: '1px solid var(--border)',
                  borderRadius: 8,
                  background: 'var(--panel)',
                }}
              >
                {String(this.state.error)}
              </pre>
              <button className="btn primary" onClick={() => window.location.reload()}>
                Reload TabVault
              </button>
            </div>
          </main>
        </div>
      );
    }
    return this.props.children;
  }
}
