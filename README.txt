UNARC HELPER 1.0.0
Windows x64  |  Portable Tauri application

What this app does
------------------
Unarc Helper checks compatible DODI and FitGirl-style Inno Setup packages for one specific problem. Some installers use AFR with a default worker count that can exceed the decoder's supported range. This can interrupt extraction and lead to unarc.dll error -11. The same error has other causes.

Using the patcher
-----------------
1. Download Unarc-Helper.exe from the GitHub release and double-click it. No installation is needed.
2. Select your original Setup.exe using Browse files. You can also drop it on the window or paste its full path.
3. If the app finds a compatible AFR command, review the detected worker count and choose Create patched copy.
4. Look for Setup_patched.exe beside Setup.exe. The original file and the data archives stay unchanged. Click Show in folder. If you trust the original installer, run Setup_patched.exe to try again.

Patch on the computer where you intend to install. The app uses one fewer worker than the available logical processors, with a minimum of one and a maximum of eight. That choice is fixed in the saved copy. A matching copy is reused. A different file with the same name is never overwritten.

Check archives
--------------
Use Check archives even if the installer cannot be patched. Choose the Setup.exe in the folder with the archives. The checker compares files with one local list, choosing the list that names the most present archives. It recognizes common MD5, SHA-1, SHA-256 and SFV lists in the installer folder and its MD5, Checksums or Verify subfolders. It checks top-level .bin, .doi, .arc, .rar, .7z and .pak files named in the list.

Missing files can include optional languages or videos. A mismatch indicates that a file differs from the list. A match does not establish that the software is safe. If there is no supported checksum list, no archive verification is possible here.

Compatibility and limits
------------------------
* Windows x64 with Microsoft Edge WebView2 Runtime. If missing, use Microsoft's Evergreen Runtime from https://developer.microsoft.com/microsoft-edge/webview2/
* The app targets unsigned Inno Setup files up to 256 MiB with a readable file table, compatible arc.ini, a recognized AFR command and a decoder advertising the supported thread option. It skips encrypted, signed and unsupported layouts. Packaging varies by release and title.
* The original real-world test case was a DODI installer for Assassin's Creed Unity. The eight-worker output matches the installer that successfully extracted all 264 files. Other layouts were tested with modified fixtures. No real FitGirl installer was available for verification.
* The patch cannot repair missing or corrupt data, a full drive, write permissions, or all unarc.dll errors. It does not replace any system DLLs or change security settings.

Trust and distribution
----------------------
This build is unsigned. No game, original installer, unpacking tool, or data archive is included. The app has no installer execution, upload, analytics or update feature. It checks file structure and consistency. It cannot determine whether any selected program is trustworthy. Only use software you trust.

This project is independent and is not affiliated with the repack authors, game developers or publishers. Keep THIRD-PARTY-NOTICES.txt with the executable when sharing.
