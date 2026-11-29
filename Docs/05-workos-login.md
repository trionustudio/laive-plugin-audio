# Login local e painel remoto com WorkOS

O motor de áudio roda independentemente da sessão do painel. O servidor HTTP escuta apenas em `127.0.0.1:7320`. Em uma instalação sem Client ID, o painel abre nesta máquina em `http://localhost:7320/`. O Bridge continua usando suas próprias interfaces e portas UDP.

## Painel remoto

Use um domínio HTTPS com certificado válido e um proxy reverso na mesma máquina do Laive. O proxy deve encaminhar HTTP e WebSocket para `http://127.0.0.1:7320`, preservar o `Host` público e sobrescrever `X-Forwarded-Proto` com `https` na conexão TLS. O HTTP público deve redirecionar para HTTPS no proxy. Restrinja a exposição do proxy à rede autorizada e mantenha a porta 7320 em loopback.

No ambiente de produção do WorkOS, configure este Client ID para o Laive, a permissão `audio:operate` na organização de operadores e um domínio de Authentication API no mesmo site do painel. Cadastre a origem HTTPS do painel nas origens web permitidas e adicione a URL da raiz ao conjunto de redirecionamentos.

Defina estas variáveis no ambiente do **processo do Laive** antes de iniciá-lo. No exemplo, o domínio da API de autenticação é `auth-api.example.com`, e o painel fica em `laive.example.com`. Use o valor exato de `issuer` publicado nos metadados OpenID do seu ambiente WorkOS ou fornecido na configuração do modo de emissão adotado.

```powershell
$env:LAIVE_PUBLIC_ORIGIN = 'https://laive.example.com'
$env:WORKOS_CLIENT_ID = 'client_XXXXXXXXXXXXXXXX'
$env:WORKOS_ISSUER = 'https://auth-api.example.com/user_management/client_XXXXXXXXXXXXXXXX'
$env:WORKOS_API_HOSTNAME = 'auth-api.example.com'
.\laive-server.exe
```

- `WORKOS_PERMISSION` substitui a permissão exigida quando usar outro slug. Com painel remoto configurado, o padrão é `audio:operate`.
- `WORKOS_AUDIENCE` deve ser preenchida se o template JWT do ambiente adicionar uma claim `aud`. O token padrão do AuthKit vincula a aplicação pela claim `client_id`.
- O painel lê o Client ID público e o domínio da API do servidor em execução. O mesmo build da interface funciona em modo local e remoto.
- As conexões WebSocket pedem um access token atualizado ao expirar e só retomam o controle e o monitor após receber um token válido da mesma conta. O cache de chaves fica no diretório de dados do usuário do processo.
- O histórico do Co-piloto autenticado é individual e detecta concorrência entre abas. O arquivo de histórico anterior continua disponível apenas no modo local, pois o registro não identifica os autores.

[Documentação de sessões do WorkOS](https://workos.com/docs/authkit/sessions) · [Domínio da Authentication API](https://workos.com/docs/custom-domains/auth-api)

## Desenvolvimento local

Execute o servidor e abra a UI em `http://127.0.0.1:5173/` com `npm run dev`. O Vite encaminha os endpoints para o Laive local. Se precisar testar login no desenvolvimento, use um ambiente WorkOS de staging, cadastre a URL local de redirecionamento e defina `WORKOS_CLIENT_ID` e `WORKOS_ISSUER` no servidor. O SDK pode usar seu modo de desenvolvimento apenas no Vite em loopback.
