# Check export, import and restore by hand

Automatic tests cannot open the Mac's save and open windows, so this check is for you, the
landlord, to run once on your own Mac. No automatic check depends on it.

Your records are in this folder:

`/Users/<your user name>/Library/Application Support/app.rentbook.desktop`

Beside it, in the same `Application Support` folder, Rentbook may keep three more things that
belong to your records:

- `app.rentbook.desktop.safety-copy` — the app's **safety copy**, a whole second set of records
  that a restore keeps. It exists only after a restore or a go back, until you delete it.
- `app.rentbook.desktop.staging` — a folder a restore works in. It is left behind only when a
  restore was interrupted, and Rentbook removes it the next time it starts.
- `app.rentbook.desktop.lock` — a small file that keeps two running copies of Rentbook from using
  your records at once. It is never deleted, and these steps leave it where it is.

Your own copy made in step 1 is called `my-copy`. It is not the app's safety copy; the two are
never mixed up in the steps below.

The steps copy your records first, move them aside for the import, and put them back at the end.
They never delete them. Do the steps in order, and paste each command into Terminal exactly as
written. If you do not see what a step says you should see, stop there and go to
[If something goes wrong](#if-something-goes-wrong).

## 1. Quit every Rentbook and copy your records

Do this before you open Rentbook again, because unlocking this version for the first time updates
your records to a newer format.

1. Quit every running copy of Rentbook with **Rentbook > Quit** (Cmd+Q), including copies started
   from other project folders or other Terminal windows. An older build does not notice the lock
   file, so it could change your records while this check moves them. No Rentbook icon is marked as
   open in the Dock, and every command that started one has ended.
2. Make a folder for this check:

   ```sh
   mkdir ~/rentbook-hand-check
   mkdir ~/rentbook-hand-check/my-copy
   ```

   They print nothing. If one says `File exists`, stop: an earlier check was left unfinished.
3. See what Rentbook keeps:

   ```sh
   ls -d ~/Library/"Application Support"/app.rentbook.desktop*
   ```

   The list shows `app.rentbook.desktop`, and may also show the `.lock`, `.safety-copy` and
   `.staging` names above. Write down which of `.safety-copy` and `.staging` are there.
4. Copy your records into your own copy, then compare the copy with the original:

   ```sh
   cp -Rp ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/my-copy/
   diff -r ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/my-copy/app.rentbook.desktop
   ```

   Both print nothing. That means the copy is complete.
5. Only if step 3 listed `app.rentbook.desktop.safety-copy`, copy it as well:

   ```sh
   cp -Rp ~/Library/"Application Support"/app.rentbook.desktop.safety-copy ~/rentbook-hand-check/my-copy/
   ```

   It prints nothing.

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

1. With Rentbook closed, move your records and the two folders beside them into the check folder:

   ```sh
   mkdir ~/rentbook-hand-check/original
   mv ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/original/
   mv ~/Library/"Application Support"/app.rentbook.desktop.safety-copy ~/rentbook-hand-check/original/
   mv ~/Library/"Application Support"/app.rentbook.desktop.staging ~/rentbook-hand-check/original/
   ```

   `mkdir` and the first `mv` print nothing. The last two print nothing when that folder was there,
   and say `No such file or directory` when there was none; both are fine.
2. Check what is left and what was moved:

   ```sh
   ls -d ~/Library/"Application Support"/app.rentbook.desktop*
   ls ~/rentbook-hand-check ~/rentbook-hand-check/original
   ```

   The first list shows only `app.rentbook.desktop.lock`, or says `No such file or directory`. The
   second shows `my-copy`, `original` and your export file, whose name ends in `.rentbook`, and
   inside `original` your `app.rentbook.desktop` plus whichever of `.safety-copy` and `.staging`
   you wrote down in step 1.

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

Rentbook now uses the imported copy, not your own records, which are in
`~/rentbook-hand-check/original`. The next part tries restore on this imported copy only.

## 7. Restore, go back and delete

1. Open **Backup**. There is no **Safety copy** section, because you moved any safety copy aside.
2. Under **Restore from an export file**, press **Choose a file** and pick the same export file.
   Its name appears.
3. Type a wrong password and press **Continue**. A warning says that everything in Rentbook now is
   replaced and that an earlier safety copy is deleted. Type `replace my records` and press
   **Restore**. A message says the password does not open the chosen file, the file name is still
   shown, and the password field is empty.
4. Type your real password, press **Continue**, type `replace my records` and press **Restore**.
   The page says not to quit Rentbook until the restore finishes, then the **Unlock Rentbook**
   screen opens.
5. Unlock with your password. Compare with your notes as in step 6; they are all the same.
6. Open **Backup**. A **Safety copy** section is shown, saying it opens with the password it last
   had or with its own recovery words.
7. Press **Go back to the safety copy**, type a wrong password and press **Continue**, then
   **Go back**. A message says the password does not open the safety copy.
8. Press **Go back to the safety copy** again, type your real password, press **Continue** and read
   that the records in use become the safety copy. Press **Go back**. The **Unlock Rentbook** screen
   opens. Unlock with your password; your records are as you noted them.
9. Open **Backup**, press **Delete the safety copy**, type `delete the safety copy` and press
   **Delete**. The **Safety copy** section disappears and the Backup page stays open.
10. Quit Rentbook as in step 1, then check that no safety copy or staging folder is left:

    ```sh
    ls -d ~/Library/"Application Support"/app.rentbook.desktop*
    ```

    The list shows `app.rentbook.desktop` and `app.rentbook.desktop.lock`, and nothing else.

## 8. Put your records back

1. With Rentbook closed, move the imported records and anything beside them out:

   ```sh
   mkdir ~/rentbook-hand-check/imported
   mv ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/imported/
   mv ~/Library/"Application Support"/app.rentbook.desktop.safety-copy ~/rentbook-hand-check/imported/
   mv ~/Library/"Application Support"/app.rentbook.desktop.staging ~/rentbook-hand-check/imported/
   ls -d ~/Library/"Application Support"/app.rentbook.desktop*
   ```

   The `.safety-copy` and `.staging` moves say `No such file or directory` when step 7 went as
   described; that is fine. The last command shows only `app.rentbook.desktop.lock`. If it shows
   anything else, stop.
2. Put your own records back, with the folders that were beside them:

   ```sh
   mv ~/rentbook-hand-check/original/app.rentbook.desktop ~/Library/"Application Support"/
   mv ~/rentbook-hand-check/original/app.rentbook.desktop.safety-copy ~/Library/"Application Support"/
   mv ~/rentbook-hand-check/original/app.rentbook.desktop.staging ~/Library/"Application Support"/
   ls ~/Library/"Application Support"/app.rentbook.desktop
   ```

   The second and third moves say `No such file or directory` for a folder you did not write down
   in step 1; that is fine. The list shows `blobs`, `rentbook.db` and `rentbook.keyfile`.
3. Start Rentbook and unlock it. Your records are as you noted them. If you had a safety copy
   before the check, the Backup page shows it again.
4. Keep `rentbook-hand-check` until you have used Rentbook normally for a few days. It holds
   encrypted copies of all your records, so then move it to the Trash.

## If something goes wrong

Quit every running Rentbook first and delete nothing. Your records are in one or more of these
places:

- `~/rentbook-hand-check/my-copy`, from step 1 on, exactly as they were before the check, with
  your safety copy if you had one;
- `~/rentbook-hand-check/original`, between steps 4 and 8;
- `~/Library/Application Support/app.rentbook.desktop`, before step 4 and after step 8.

To go back to the start, make sure Rentbook is closed, move whatever is in the last place out of the
way if it is there, together with any safety copy and staging folder beside it, and copy your own
copy in:

```sh
mkdir ~/rentbook-hand-check/set-aside
mv ~/Library/"Application Support"/app.rentbook.desktop ~/rentbook-hand-check/set-aside/
mv ~/Library/"Application Support"/app.rentbook.desktop.safety-copy ~/rentbook-hand-check/set-aside/
mv ~/Library/"Application Support"/app.rentbook.desktop.staging ~/rentbook-hand-check/set-aside/
cp -Rp ~/rentbook-hand-check/my-copy/app.rentbook.desktop ~/Library/"Application Support"/
cp -Rp ~/rentbook-hand-check/my-copy/app.rentbook.desktop.safety-copy ~/Library/"Application Support"/
```

If `mkdir` says `File exists`, an earlier attempt already made that folder: pick another name, such
as `set-aside-2`, in all four lines. A `mv` that says `No such file or directory` had nothing to
move, and the last `cp` says it when you had no safety copy; both are fine. Leave
`app.rentbook.desktop.lock` where it is.
