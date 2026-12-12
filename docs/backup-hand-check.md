# Check export and import by hand

Automatic tests cannot open the Mac's save and open windows, so this check is for you, the
landlord, to run once on your own Mac after the import screen is finished. No automatic check
depends on it.

Your records are in this folder:

`/Users/<your user name>/Library/Application Support/app.rentbook.desktop`

The steps copy that folder first, move it aside for the import, and put it back at the end. They
never delete it. Do the steps in order, and paste each command into Terminal exactly as written. If
you do not see what a step says you should see, stop there and go to
[If something goes wrong](#if-something-goes-wrong).

## 1. Quit Rentbook and copy your records

Do this before you open Rentbook again, because unlocking this version for the first time updates
your records to a newer format.

1. Quit Rentbook with **Rentbook > Quit** (Cmd+Q). Its icon is no longer marked as open in the Dock.
   If you started it from Terminal, that command has ended too.
2. Make a folder for this check:

   ```sh
   mkdir ~/rentbook-hand-check
   ```

   It prints nothing. If it says `File exists`, stop: an earlier check was left unfinished.
3. Copy your records into it, then compare the copy with the original:

   ```sh
   cp -Rp ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/safety-copy
   diff -r ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/safety-copy
   ```

   Both print nothing. That means the copy is complete.

## 2. Note what you have

1. Start Rentbook (`npm run tauri:dev` in the project folder) and unlock it. The Overview opens.
2. Open **Documents**. You need at least one image and one PDF. If one is missing, add any harmless
   file of that kind; you can delete it after the check.
3. On paper, write down:
   - how many properties, units, tenants and leases there are;
   - the rent, start date and end date of one lease, and what its ledger says is owed;
   - which leases the Arrears page lists, and what each one owes;
   - how many documents there are, and the names of one image and one PDF.

## 3. Export

1. Open **Backup** and press **Export**. A save window opens.
2. Choose the `rentbook-hand-check` folder in your home folder, not the folder that holds your
   records, and save.
3. While the button says **Exporting…**, drag the Rentbook window around. It moves, and the
   spinning wait cursor does not appear. With few documents the export may end before you can try.
4. The page says **Export finished. All your records and documents are in the file.** If it lists
   left-out documents instead, write down their names; they will not open after the import.
5. Quit Rentbook as in step 1.

## 4. Move your records aside

1. With Rentbook closed, run:

   ```sh
   mv ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/original
   ls ~/rentbook-hand-check
   ```

   The list shows `original`, `safety-copy` and your export file, whose name ends in `.rentbook`.

## 5. Import

1. Start Rentbook. It says **Set up Rentbook**, because it finds no records. If it asks you to
   unlock instead, quit; your records were not moved aside.
2. Do not create a vault. Press **Import an export file**.
3. Press **Choose a file** and pick the export file. Its name appears on the screen.
4. Type a wrong password and press **Import**. A message says the password does not open the file,
   and the file name is still shown.
5. Type your real password and press **Import**. The **Unlock Rentbook** screen opens.

## 6. Compare

1. Unlock with your password. The Overview opens.
2. Compare the properties, units, tenants, leases, the one lease's rent, dates and ledger, the
   Arrears page and the number of documents with your notes. They are all the same.
3. Open the image and the PDF you noted. Both are shown.
4. Quit Rentbook as in step 1. The next part is safe only when it is closed.

## 7. Put your records back

1. With Rentbook closed, move the imported records out, then put your own back:

   ```sh
   mv ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/imported
   ls ~/Library/"Application Support"/app.rentbook.desktop
   ```

   The second command says `No such file or directory`. If it lists files instead, stop.

   ```sh
   mv ~/rentbook-hand-check/original ~/Library/"Application Support"/app.rentbook.desktop
   ls ~/Library/"Application Support"/app.rentbook.desktop
   ```

   The list shows `blobs`, `rentbook.db` and `rentbook.keyfile`.
2. Start Rentbook and unlock it. Your records are as you noted them.
3. Keep `rentbook-hand-check` until you have used Rentbook normally for a few days. It holds
   encrypted copies of all your records, so then move it to the Trash.

## If something goes wrong

Quit Rentbook first and delete nothing. Your records are in one or more of these places:

- `~/rentbook-hand-check/safety-copy`, from step 1 on, exactly as they were before the check;
- `~/rentbook-hand-check/original`, between steps 4 and 7;
- `~/Library/Application Support/app.rentbook.desktop`, before step 4 and after step 7.

To go back to the start, make sure Rentbook is closed, move whatever is in the last place out of the
way if it is there, and copy the safety copy in:

```sh
mv ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/set-aside
cp -Rp ~/rentbook-hand-check/safety-copy ~/Library/"Application Support"/app.rentbook.desktop
```

If the first command says `No such file or directory`, there was nothing to move; run the second
one.
