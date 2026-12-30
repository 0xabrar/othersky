"""Start each client only after the local server has reset its private X windows."""
import os
import subprocess
import sys

scene = os.environ.get("SCENE", "all")
server = subprocess.Popen([os.environ["PRETEND_SERVER"], scene, "--windows", "--short-login"],
                          text=True, stdout=subprocess.PIPE)
try:
    for line in server.stdout:
        if line.startswith("OTHERSKY_PRETEND="):
            os.environ["OTHERSKY_PRETEND"] = line.strip().split("=", 1)[1]
        else:
            print(line.strip(), flush=True)
        if line.startswith("Start a session for "):
            os.environ["SCENE"] = line.split()[-1]
            subprocess.run(sys.argv[1:], check=True, timeout=90)
    sys.exit(server.wait())
finally:
    if server.poll() is None:
        server.terminate()
        server.wait()
