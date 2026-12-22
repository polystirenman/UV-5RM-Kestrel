# Programming Kestrel with CHIRP

You can read, edit and write the channels of a radio that runs Kestrel in [CHIRP](https://chirpmyradio.com),
over the normal Baofeng programming cable. CHIRP doesn't know Kestrel by itself, so you load a small driver file
into it first: [`chirp/kestrel_chirp.py`](../chirp/kestrel_chirp.py).

> **Pick "UV-5RM Kestrel", not "UV-5RM".** CHIRP's own Baofeng entries are for the factory firmware and can't
> talk to a radio that runs Kestrel. The right entry appears after you load the driver.

## What you need

- A radio with Kestrel installed. The driver was made for and tested with v1.1.4; if yours is older,
  [update it](INSTALL.md) first.
- A current CHIRP from [chirpmyradio.com](https://chirpmyradio.com). Tested with CHIRP next-20261218 on a Mac.
- A Baofeng programming cable, pushed **all the way** into the radio.

## 1. Download the driver

Open **[kestrel_chirp.py](../chirp/kestrel_chirp.py)** on GitHub and press the **Download raw file** button (the arrow
above the code, on the right). Keep the file somewhere you'll find it again. It must end in `.py`: if your browser
saved it as `kestrel_chirp.py.txt`, rename it.

If you downloaded the whole repository, the file is in the `chirp` folder.

## 2. Turn on Developer Mode (once)

1. In CHIRP, choose **Help → Developer Mode**.
2. Close CHIRP and open it again. It remembers the setting.

## 3. Load the driver (each time you start CHIRP)

1. Choose **File → Load Module…**
2. CHIRP warns that modules can be dangerous. It shows this for every module, because a module is a program that
   runs on your computer. Only load a driver you got from this repository. Choose **Yes** to go on.
3. Pick `kestrel_chirp.py`.

CHIRP forgets the driver when you close it, so do this again next time, also before you open a saved Kestrel
`.img` file.

## 4. Download from the radio

1. Turn the radio on and leave it on its **main screen**, with the cable connected.
2. Choose **Radio → Download from radio…**
3. Set **Port** to your cable, **Vendor** to **Baofeng** and **Model** to **UV-5RM Kestrel**, then click **OK**.

It takes about ten seconds, and the radio restarts at the end.

**Save this first list** with **File → Save As**: it's your backup. If something goes wrong later, open it and
upload it.

## 5. Edit

Edit the list as for any other radio. These columns work in their own way on Kestrel:

| Column | What to know |
|---|---|
| Name | Up to 12 characters |
| Mode | FM, NFM (narrow), AM, NAM (narrow AM) or USB |
| Duplex | **off** makes the channel receive only. **split** takes the transmit frequency from Offset |
| Power | High, Medium or Low |
| Skip | **S** takes the channel out of the scan list |

Four more settings are Kestrel's own. To see them as columns, turn on **View → Show extra fields**. Or right-click
a channel, choose **Properties** and open the **Extra** tab.

| Setting | What it does |
|---|---|
| TX lock | The channel never transmits. Airband channels (108 to 137 MHz) always stay locked |
| Busy lock | No transmitting while the channel is busy |
| Scramble | Voice scrambler, off or 1 to 8. Both radios need the same value |
| Band groups | The **BAND** key's groups this channel is in: `all`, or numbers such as `1,3` |

**To change many channels at once,** select them, right-click, choose **Properties**, make the change and click **OK**.

## 6. Upload to the radio

1. Leave the radio on its main screen.
2. Choose **Radio → Upload to radio…** and click **OK**.

The driver writes only the parts of the list that changed, then reads them back to check. The radio restarts when
it's done. If the cable comes loose partway, reconnect it and upload again.

> **Download before you edit.** An upload makes the radio's channels the same as the list in CHIRP, TX locks
> included. An old list undoes changes you made on the radio since.

## What CHIRP doesn't change

The driver handles channels only. Settings, apps and calibration stay as they are. Use the radio's
Settings app or the [web flasher](https://polystirenman.github.io/UV-5RM-Kestrel/web/) for those.

CHIRP can't install Kestrel either: that takes the web flasher or the [Python tools](INSTALL.md).

## If something doesn't work

| Problem | Try |
|---|---|
| No **UV-5RM Kestrel** in the model list | Load the driver again (step 3). CHIRP forgets it when you close it |
| No **Load Module** in the File menu | Turn on Developer Mode and restart CHIRP (step 2) |
| "The radio didn't answer" | Turn the radio off and on, and leave it on its main screen, not in a menu or app. Push the cable in harder. Check the port |
| CHIRP can't open the port | Close the web flasher and any other program that uses the cable |
| CHIRP says the radio doesn't run Kestrel | The driver only works with Kestrel. For the factory firmware use CHIRP's own entry |
| A TX lock comes back on | It's an airband channel. Those always stay locked |
| A saved `.img` file doesn't open | Load the driver first, then open the file |

Something else? [Report it](https://github.com/polystirenman/UV-5RM-Kestrel/issues), with CHIRP's debug log
(**Help → Open debug log**). The log includes your computer's name and
file names, so take out anything you don't want to be public.

## Without the driver

You can also export a list from CHIRP as CSV and load it with the web flasher's **Channels** page or the
[Python tools](INSTALL.md#channels-from-a-chirp-csv).
