"""Run only with a dedicated, already booted iOS simulator and synthetic loopback API."""
import os
import pathlib
import plistlib
import subprocess
import time
import urllib.request
import uuid

root = pathlib.Path(os.environ["DOGCODES_TEST_DATA"])
device = str(uuid.UUID(os.environ["DOGCODES_TEST_SIMULATOR"])).upper()
api = os.environ["DOGCODES_TEST_API"].rstrip("/")
order = str(uuid.UUID(os.environ["DOGCODES_TEST_ID"]))
assert api.startswith("http://127.0.0.1:") and api.split(":")[-1].isdigit()
source = pathlib.Path(__file__).with_name("Probe.swift")
bundle = "dev.dogcodes.orderprobe"
app = root / "OrderProbe.app"
app.mkdir()
with open(app / "Info.plist", "wb") as out:
    plistlib.dump(dict(CFBundleIdentifier=bundle, CFBundleExecutable="Probe",
                       CFBundleName="OrderProbe", CFBundlePackageType="APPL",
                       CFBundleVersion="1", CFBundleShortVersionString="1.0",
                       UILaunchScreen={}, UIDeviceFamily=[1],
                       NSAppTransportSecurity={"NSAllowsLocalNetworking": True}), out)
run = subprocess.check_call
sim = ["xcrun", "simctl"]
for sdk, target, path in [("macosx", "arm64-apple-macosx14.0", root / "Desktop"),
                          ("iphonesimulator", "arm64-apple-ios17.0-simulator", app / "Probe")]:
    run(["xcrun", "--sdk", sdk, "swiftc", "-parse-as-library", "-target", target, source, "-o", path], timeout=180)
run(["codesign", "--sign", "-", "--force", app])
run(sim + ["install", device, app])
try:
    chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
    html = subprocess.check_output([chrome, "--headless", "--no-first-run", "--disable-background-networking",
                                    "--user-data-dir=" + str(root / "Browser"), "--dump-dom",
                                    api + "/" + order + "/web"], timeout=45)
    assert (order + " PAID").encode() in html
    with subprocess.Popen([root / "Desktop", api, order]) as desktop:
        try:
            run(sim + ["launch", device, bundle, api, order], timeout=60)
            for _ in range(100):
                if desktop.poll() is not None:
                    raise RuntimeError(f"Probe exited {desktop.returncode}")
                with urllib.request.urlopen(api + "/" + order + "/status", timeout=2) as res:
                    result = res.read().decode()
                if result == "desktop,phone,web":
                    print(order, "PAID", result)
                    break
                time.sleep(0.3)
            else:
                raise RuntimeError("Unconfirmed state: " + result)
        finally:
            desktop.terminate()
finally:
    run(sim + ["uninstall", device, bundle])
