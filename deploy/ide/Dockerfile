# The Workspace editor: OpenVSCode Server (MIT) with Python, git, the loamz SDK and CLI, the Loamz extension and the notebook and Python
# extensions from Open VSX. Built by scripts/build-ide-image.sh (it stages sdk/ and the .vsix beside this file). One container per person.
FROM gitpod/openvscode-server:1.105.1@sha256:5e7b8750749f282940a799ed59ccd02fac698ef6744f9113ac01c0ef8e76485e
USER root
RUN apt-get update \
 && apt-get install -y --no-install-recommends python3 python3-pip python3-venv git ca-certificates curl openssh-client \
 && rm -rf /var/lib/apt/lists/*
# rclone (MIT) keeps Home and Shared in step with the volumes over WebDAV (deploy/ide/sync.sh).
RUN apt-get update && apt-get install -y --no-install-recommends unzip && rm -rf /var/lib/apt/lists/* \
 && curl -fsSL -o /tmp/rclone.zip https://downloads.rclone.org/v1.76.0/rclone-v1.76.0-linux-amd64.zip \
 && unzip -q -j /tmp/rclone.zip '*/rclone' -d /usr/local/bin && chmod 755 /usr/local/bin/rclone && rm /tmp/rclone.zip
# The SDK needs Python 3.11 or newer, the base image has 3.10: uv (Apache-2.0/MIT) fetches 3.12 into one virtual environment for everything.
COPY uv.txt requirements.txt /tmp/lock/
RUN pip3 install --no-cache-dir --require-hashes -r /tmp/lock/uv.txt
COPY sdk /opt/loamz-sdk
ENV UV_PYTHON_INSTALL_DIR=/opt/python UV_LINK_MODE=copy
RUN uv venv --python 3.12 /opt/venv \
 && uv pip install --python /opt/venv/bin/python --require-hashes -r /tmp/lock/requirements.txt \
 && uv pip install --python /opt/venv/bin/python --no-deps /opt/loamz-sdk \
 && chmod -R a+rX /opt/python /opt/venv
# git asks `git-credential-loamz` (the SDK) for the token the person saved in the console.
RUN git config --system credential.helper loamz
# MLflow signs its requests with the editor's token (sdk/src/loamz/mlflow_auth.py).
ENV PATH=/opt/venv/bin:$PATH MLFLOW_TRACKING_AUTH=loamz
COPY loamz.vsix /opt/loamz.vsix
COPY settings.json /opt/ide-settings.json
COPY defaults.json /opt/defaults.json
COPY loamz-icon.svg icon-192.png /opt/brand/
COPY start.sh /opt/start.sh
COPY sync.sh identity.sh /opt/
# Settings a person gets before they change anything: VS Code keeps user settings in the browser, so they go in the product's defaults.
# The Loamz mark where VS Code shows its own: the title bar's corner, the browser tab, and the name.
RUN cp /opt/brand/loamz-icon.svg /home/.openvscode-server/out/media/code-icon.svg \
 && cp /opt/brand/icon-192.png /home/.openvscode-server/resources/server/code-192.png \
 && cp /opt/brand/icon-192.png /home/.openvscode-server/resources/server/favicon.ico \
 && sed -i 's/"nameShort": "OpenVSCode Server"/"nameShort": "Loamz Code"/; s/"nameLong": "OpenVSCode Server"/"nameLong": "Loamz Code"/' /home/.openvscode-server/product.json
RUN python3 -c "import json;p='/home/.openvscode-server/product.json';d=json.load(open(p));d['configurationDefaults']=json.load(open('/opt/defaults.json'));json.dump(d,open(p,'w'),indent=2)"
# The web server sends the browser the product defaults, so they never arrive; add them to the page's own config (where VS Code reads configurationDefaults).
RUN python3 -c "import json;p='/home/.openvscode-server/out/server-main.js';s=open(p).read();a=',productConfiguration:x,callbackRoute';assert s.count(a)==1;d=json.dumps(json.load(open('/opt/defaults.json')),separators=(',',':'));open(p,'w').write(s.replace(a,',configurationDefaults:'+d+a))"
USER openvscode-server
# Extensions come from Open VSX only (the image's default gallery).
RUN ${OPENVSCODE_SERVER_ROOT}/bin/openvscode-server \
      --install-extension /opt/loamz.vsix \
      --install-extension ms-python.python \
      --install-extension ms-toolsai.jupyter \
      --install-extension detachhead.basedpyright \
      --install-extension charliermarsh.ruff \
 && mkdir -p /home/workspace/.openvscode-server/data/Machine
COPY --chown=openvscode-server settings.json /home/workspace/.openvscode-server/data/Machine/settings.json
COPY --chown=openvscode-server settings.json /home/workspace/.openvscode-server/data/User/settings.json
ENV OPENVSCODE_SERVER_ROOT=/home/.openvscode-server
EXPOSE 3000
ENTRYPOINT ["/bin/sh", "/opt/start.sh"]
