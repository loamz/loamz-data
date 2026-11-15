# The Workspace editor: OpenVSCode Server (MIT) with Python, git, the loamz SDK and CLI, the Loamz extension and the notebook and Python
# extensions from Open VSX. Built by scripts/build-ide-image.sh (it stages sdk/ and the .vsix beside this file). One container per person.
FROM gitpod/openvscode-server:1.105.1
USER root
RUN apt-get update \
 && apt-get install -y --no-install-recommends python3 python3-pip python3-venv git ca-certificates curl openssh-client \
 && rm -rf /var/lib/apt/lists/*
# rclone (MIT) keeps Home and Shared in step with the volumes over WebDAV (deploy/ide/sync.sh).
RUN apt-get update && apt-get install -y --no-install-recommends unzip && rm -rf /var/lib/apt/lists/* \
 && curl -fsSL -o /tmp/rclone.zip https://downloads.rclone.org/v1.76.0/rclone-v1.76.0-linux-amd64.zip \
 && unzip -q -j /tmp/rclone.zip '*/rclone' -d /usr/local/bin && chmod 755 /usr/local/bin/rclone && rm /tmp/rclone.zip
# The SDK needs Python 3.11 or newer, the base image has 3.10: uv (Apache-2.0/MIT) fetches 3.12 into one virtual environment for everything.
RUN pip3 install --no-cache-dir uv
COPY sdk /opt/loamz-sdk
ENV UV_PYTHON_INSTALL_DIR=/opt/python UV_LINK_MODE=copy
RUN uv venv --python 3.12 /opt/venv \
 && uv pip install --python /opt/venv/bin/python "/opt/loamz-sdk[notebook,arrow]" ipykernel pandas \
 && chmod -R a+rX /opt/python /opt/venv
ENV PATH=/opt/venv/bin:$PATH
COPY loamz.vsix /opt/loamz.vsix
COPY settings.json /opt/ide-settings.json
COPY start.sh /opt/start.sh
COPY sync.sh /opt/sync.sh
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
