import { Component, type ErrorInfo, type ReactNode } from 'react';

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends Component<Props, State> {
  public state: State = { hasError: false, message: '' };

  public static getDerivedStateFromError(error: Error): State {
    return { hasError: true, message: error.message };
  }

  public componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('Erro na interface Laive Áudio Driver:', error, info);
  }

  public render() {
    if (this.state.hasError) {
      return (
        <div className="app-shell">
          <div className="panel">
            <h2 className="panel-title">Ocorreu um erro na interface</h2>
            <p className="panel-subtitle">
              O motor de áudio continua operando em segundo plano. Detalhe: {this.state.message}
            </p>
            <button
              type="button"
              className="btn btn-active"
              onClick={() => window.location.reload()}
            >
              Recarregar painel
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}
