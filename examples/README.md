# Example applications

Small applications that fail on purpose, to show what suzzai receives. Both contain made-up passwords, which should arrive as `[redacted]`.

Start suzzai, create an application and an SDK key there, then run one of these from the repository's folder.

**Express**

```sh
pnpm install && pnpm build:sdk
cd examples/express
SUZZAI_API_KEY=szi_... pnpm start    # http://localhost:3001/payments/42
```

**Laravel**

```sh
cd examples/laravel
cp .env.example .env                 # then set SUZZAI_API_KEY
composer install
php artisan key:generate
php artisan serve                    # http://localhost:8000/payments/42
```

`verify.mjs` does all of this automatically against a new installation. To run it: `./deploy/smoke-test.sh express laravel`.
