# NetWatch Pro 3.1.1: one-PC test

Pick one dispatch-like PC with CAD and a Cradlepoint. A GPS or CAD problem could affect dispatch, so use a
spare or out-of-service unit if you have one.

Download: https://github.com/meowserkat/claude-projects/releases/download/netwatchpro-v3.1.1/NetWatchProSetup.exe

PC: ______  Windows version and language: ______  Date: ______

If the PC already has NetWatch Pro, first copy `config\config.json` from the install folder somewhere safe.

## 1. Install by clicking through

- [ ] "Windows protected your PC" (if shown): **More info**, **Run anyway**
- [ ] Welcome, folder, install and finish pages look right
- [ ] With **Launch now** ticked, the app opens
- [ ] Desktop and Start menu shortcuts exist
- [ ] On an upgrade, your targets and settings are still there

## 2. Cradlepoint and CAD together

Router: NMEA over UDP to the **subnet broadcast address**, port **17335**. A unicast feed reaches only one program.

In Settings, GPS: enabled, port 17335. Leave **Only accept from IP** blank for now.

- [ ] CAD started first, then NetWatch Pro: **both** show a position
- [ ] Exit both. NetWatch Pro started first, then CAD: **both** show a position
- [ ] The GPS tab position is correct; speed and heading change while moving
- [ ] Altitude and satellites stay blank (expected: the router sends no GGA or GSV)
- [ ] Cut the fix or the feed (antenna off, or router output off): GPS goes **Offline** after the timeout (default 10 s)
- [ ] Restore it: GPS goes **Online**, and the log shows how long it was out
- [ ] Set **Only accept from IP** to the router's LAN address: GPS stays Online. If it goes Offline, the Live Log
      names the address it ignored
- [ ] CAD still works normally after 30 minutes or more

If only one program gets the position, note which was started first. CAD may not allow sharing the port.

## 3. Tray icon at logon

- [ ] Settings, Startup: tick **Launch on Windows login**
- [ ] Restart the PC and log on: the icon appears (check the **^** arrow) and is green
- [ ] Unplug the network: red icon, window pops up, log shows OFFLINE. Plug it in: green again

## 4. Sounds

In Settings, choose **Custom audio file**, **Browse**, then **▶ Test**.

- [ ] An mp3 plays to the end
- [ ] An aac plays to the end (depends on the PC's codecs)
- [ ] A real event (unplug the network) plays the chosen WAN sound

## 5. E-mail (only if you use it)

SMTP settings are not in the Settings window. Edit `log_submit` in `config\config.json` with the app closed
(see `deploy_config.json` for the field names). The password is stored in plain text, so use a send-only mailbox.

- [ ] Settings, Logging, **Submit Logs Now** reports success
- [ ] The e-mail arrives with the zip attached

## 6. Looks

- [ ] Main window, every tab, and every Settings tab: nothing overlapped or cut off
- [ ] Deskband strip, row and column: buttons fully visible
- [ ] At 125% or 150% display scaling, if any dispatch PC uses it
- [ ] Note any Live Log lines cut off at the right edge (known in 3.0.0)

## 7. Non-English Windows (only if you have such PCs)

- [ ] Installs, and a standard user can save settings

## Results

Anything that failed, with what you saw and the time it happened:

For a problem, keep `logs\netwatchpro.log` from the install folder. It can contain positions and IP addresses,
so check it before sharing.
