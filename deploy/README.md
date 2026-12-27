# Objava Elektrarna.si na NEOSERV VPS

Navodila predpostavljajo Linux VPS z dostopom SSH in eno javno domeno ali poddomeno.

## 1. Pripravi VPS in domeno

Uporabi podatke za SSH iz Moj NEOSERV. Na VPS namesti Docker Engine s Compose vtičnikom po navodilih za svoj operacijski sistem. Preveri, ali sta spletni vrati 80 in 443 prosti. Če ju uporablja obstoječ spletni strežnik, pred zagonom uskladi, kateri strežnik bo sprejemal javni promet. [Dostop do NEOSERV VPS](https://www.neoserv.si/podpora/nevzdrzevano-vps-gostovanje) · [Docker za Ubuntu](https://docs.docker.com/engine/install/ubuntu/) · [Docker za Debian](https://docs.docker.com/engine/install/debian/)

```sh
cat /etc/os-release
docker compose version
sudo ss -ltnp '( sport = :80 or sport = :443 )'
```

Pri ponudniku, ki upravlja DNS za izbrano domeno, usmeri zapis A na javni IPv4 VPS-ja. Zapis AAAA dodaj, če VPS sprejema spletni promet tudi prek IPv6. Omogoči dostop do vrat TCP 80 in 443. Caddy uporabi domeno iz `APP_DOMAIN` in sam uredi HTTPS. [DNS gostovanje NEOSERV](https://www.neoserv.si/podpora/dns-gostovanje) · [Caddy in HTTPS](https://caddyserver.com/docs/automatic-https)

## 2. Prenesi projekt in nastavi okolje

Na VPS kloniraj vejo repozitorija, ki vsebuje `compose.prod.yaml` in mapo `deploy`. Če je repozitorij zaseben, lahko VPS-ju dodeliš bralni dostop z ločenim ključem. [GitHub deploy keys](https://docs.github.com/en/authentication/connecting-to-github-with-ssh/managing-deploy-keys)

```sh
git clone git@github.com:LASTNIK/REPOZITORIJ.git ~/elektrarna
cd ~/elektrarna
test ! -e .env.production && install -m 600 deploy/.env.example .env.production
nano .env.production
```

V `APP_DOMAIN` vpiši izbrano domeno brez `https://` ali zaključne poševnice. Z ukazom `openssl rand -hex 32` posebej ustvari vrednost za vsako od `MYSQL_PASSWORD`, `MYSQL_ROOT_PASSWORD`, `API_HMAC_KEY` in `AUTH_SECRET`. Če boš omogočil samodejno osveževanje Moj Elektro, na enak način ustvari še `MOJ_ELEKTRO_ENCRYPTION_KEY`. Skrivnosti shrani zunaj repozitorija.

Za Google prijavo vpiši oba podatka OAuth odjemalca in v Google Cloud nastavi pooblaščeni naslov za povratni klic `https://IZBRANA_DOMENA/api/auth/callback/google`. [Nastavitev Google OAuth](https://developers.google.com/identity/protocols/oauth2/web-server)

## 3. Zaženi in preveri

```sh
docker compose --env-file .env.production -f compose.prod.yaml up -d --build --wait --wait-timeout 240
docker compose --env-file .env.production -f compose.prod.yaml ps
curl -fsS https://IZBRANA_DOMENA/api/health
```

Prvi zagon zgradi obe sliki in izvede migracije v novi MySQL bazi. Po uspešnem odzivu `{"status":"ok"}` odpri stran v brskalniku, ustvari račun in dodaj merilno mesto prek uvoza ali povezave Moj Elektro.

Za pregled napake uporabi dnevnike.

```sh
docker compose --env-file .env.production -f compose.prod.yaml logs --tail 100 caddy frontend backend mysql
```

Pred prihodnjimi posodobitvami shrani varnostno kopijo MySQL izven VPS-ja. Za posodobitev prevzemi nove spremembe veje in ponovi ukaz `up -d --build` z istima datotekama Compose in okolja.

Obnovo kopije lahko preveriš v [lokalni vaji s sintetičnimi podatki](restore-rehearsal.md).
