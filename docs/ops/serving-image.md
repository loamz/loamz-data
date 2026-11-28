# The serving image

A model endpoint runs `mlflow models serve` in a gVisor sandbox on a compute machine. The sandbox has no network, so nothing is installed
when it starts: the root filesystem carries everything scoring needs, and a model's own `requirements.txt` is not read.

Build it once per machine, next to the SQL image:

    server/runner/rootfs/build.sh --serving        # ~/.cache/loamz/rootfs-serving
    LOAMZ_SERVING_ROOTFS=~/.cache/loamz/rootfs-serving loamz-runner agent

Without `LOAMZ_SERVING_ROOTFS` the machine still runs SQL and jobs, and a serve run sent to it fails at once and says so. The SQL image
stays small; the serving image is separate and chosen by run kind.

## What is in it

`server/runner/rootfs/Dockerfile.serving`, on Python 3.14 (the version the models are saved with here), with these pinned:

| package | why |
| --- | --- |
| mlflow-skinny 3.18.0 | `mlflow models serve` and the scoring server (FastAPI and uvicorn come with it) |
| scikit-learn 1.9.1, scipy 1.18.1 | the flavor served now |
| skops 0.16.0 | how MLflow 3.18 saves scikit-learn models by default |
| numpy 2.5.4, pandas 3.1.1, pyarrow 26.0.1 | the scoring server turns JSON into data frames |

`/opt/versions.txt` in the image lists every installed version.

## What a model must bring

A model whose flavor or libraries are not in the table fails to load, and the endpoint shows the reason in its log (the tail of what the
sandbox printed). Add a flavor by adding its library here and rebuilding; there is no per-model install. A model saved with a different
scikit-learn version may load with a warning or fail: save and serve with the same versions.

## How it runs

The model's files are downloaded by the runner into a folder of its own and mounted read-only at `/inputs/model`. A small forwarder
(`server/runner/src/sandbox/loamz_serve.py`) starts the scorer on the sandbox's loopback and connects out to a private Unix socket the
runner listens on, because the runner cannot reach the sandbox's loopback. Requests and answers pass over that socket one at a time per
connection, at most eight at once, 4 MiB each way, and 55 seconds for the scorer. Bodies are never logged.
