---
title: While others watch
description: For streams, calls and shared screens. One switch shows passwords, keys, tokens and all of .env files as stars, in the text, in output and in lists.
---
{{View > Hide Secrets}}, or the setting {{setting:hide_secrets}}, switches the stars on and off.

![A .env file with Hide secrets on: the names stay, every value is eight stars.](shot:secrets-env)

## What turns into stars

While it is on:

- **Every value in `.env` files** and others made for logins, such as `.env.local`, `.envrc`, `.npmrc`, `.netrc` and
  `.pgpass`, and in copies of them such as `.env.bak`, shows as stars, whatever its name is, also in lines that are
  commented out. A file named after the one secret it keeps, such as `db_password.txt`, is all stars.
- **In other files**, stars stand for the values that belong to names such as `password`, `api_key` or `token`, also
  when they are on the lines below; for the cells under a head such as `password` in a table of a text, a `.csv` file or
  the output of a database; for what a Kubernetes secret keeps; for passwords in addresses, commands and calls such as
  `new PDO(…)`; for private keys; and for tokens with a well-known beginning.
- **Everywhere else**: what the `.env` files of your project call a password, a key or a token, or what looks like
  one, shows as stars wherever it turns up: in the output of builds, in results, lists, titles and messages. Short
  values and everyday words such as `postgres` do not, as they would hide half of the text.

![A program that prints the .env file: in its output the password inside the address and the keys are stars too.](shot:secrets-output)

## What stays the same

- It is always eight stars, and the caret passes them as one sign, so they do not tell how long a secret is.
- The files keep their values, and copying and saving work as always.
- A project cannot switch the stars off.
- Show Unsaved Changes hides what the file hides.

## Limits {#limits}

> [!WARNING]
> It looks for what is commonly secret. It cannot know every secret, so look at a file once before you show it.

- In a [large file](large-files.html) and in a line of more than 1 MB it only reads about 16 KB before the text that
  shows: a value that goes on for longer than that, or a list with the name of the secret far above, may show there.
- Files that may hold secrets, and large texts, cannot be shown as bytes while this is on.

## Long values

Hashes, keys and addresses of 127 characters or more show their beginning and their end
({{setting:shorten_long_values}}, {{setting:shorten_from}}). A click on the dots shows the rest, a caret inside opens it,
and copying takes all of it: the file keeps every character.

![A receipt of a blockchain: the long hashes show their beginning and their end.](shot:long-values)
