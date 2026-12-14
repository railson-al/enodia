# Disposable OpenSSH target for integration tests. Synthetic credentials only.
FROM ubuntu:26.04
RUN apt-get update \
 && apt-get install -y --no-install-recommends openssh-server tmux procps \
 && rm -rf /var/lib/apt/lists/* /etc/ssh/ssh_host_* \
 && useradd --create-home --shell /bin/bash tester \
 && echo 'tester:correct-horse' | chpasswd \
 && install -d -o tester -g tester -m 700 /home/tester/.ssh
ENV LANG=C.UTF-8
COPY entrypoint.sh /entrypoint.sh
EXPOSE 22
ENTRYPOINT ["/bin/sh", "/entrypoint.sh"]
