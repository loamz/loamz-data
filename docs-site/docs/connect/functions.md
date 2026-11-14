# Functions as tools

A function is a catalog object that can be listed as an agent tool and called by ID. It runs as the caller: `EXECUTE` on the function does not grant access to its inputs. A SQL function uses named `:parameter` values and reads tables through the ordinary governed SQL path. A Python function reads its declared volumes as the caller and receives its arguments in `/workspace/args.json`; its last stdout line must be one JSON value.

The limit is 16 parameters, eight Python volume reads, 64 KiB of arguments, 60 seconds, 1 GiB memory and scratch, and 4 MiB of output. A caller can have at most eight calls active. Functions need a compute agent that can enforce memory and process limits. Calls return a run ID and state; pending runs can be followed through the run API.
