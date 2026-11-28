# 05 — Login com WorkOS AuthKit

O painel exige login; o servidor Rust valida o token no WebSocket. O **áudio** nunca depende do login:
sem internet ou sem sessão, o motor continua entregando o master ao OBS/vMix.

## 1. Dashboard do WorkOS (feito por você)

1. Ambiente **Staging** para desenvolvimento, **Production** para uso real (usuários separados).
2. **Authentication** › habilitar os métodos desejados (e-mail + senha, Google, etc.).
3. **Redirects** › adicionar os *redirect URIs*:
   - `http://localhost:7320/` (app instalado)
   - `http://localhost:5173/` (apenas desenvolvimento)
   - Painel remoto por IP da rede (`http://192.168.x.x:7320/`): **não funciona** em produção sem HTTPS.
4. **API Keys** › copiar o **Client ID** (`client_...`). É público; não copie a API Key secreta.
5. Domínio de autenticação próprio (opcional, só Production): `auth.davarian.com`, **não** o host da plataforma do diretor de TV.

## 2. Painel (UI)

Criar `ui/.env.local`:

```
VITE_WORKOS_CLIENT_ID=client_XXXXXXXXXXXXXXXX
```

Depois `npm run build` em `ui/`.

## 3. Servidor (Rust)

Definir a variável de ambiente **antes** de iniciar o `laive-server`:

```powershell
$env:WORKOS_CLIENT_ID = "client_XXXXXXXXXXXXXXXX"
.\target\debug\laive-server.exe
```

- Sem `WORKOS_CLIENT_ID` o servidor roda **sem login** e registra um aviso no log.
- As chaves públicas do WorkOS ficam em cache em `workos-jwks.json` ao lado do executável.
  Na primeira execução é preciso internet; depois o cache basta.

## 4. Decisões pendentes

- Mesma conta na plataforma do diretor de TV: usar o mesmo ambiente/Client ID (login único).
- Se nem todo usuário da plataforma deve usar o áudio: definir um papel/permissão (ex.: `audio`) e o servidor conferir a claim, ou usar um segundo Client ID.
- HTTPS para o painel remoto por IP da rede.
