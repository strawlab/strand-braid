#!/bin/bash -x
set -o errexit

ARCH=`arch`

# Download pylon and unpack it into /opt/pylon, where the shim looks for it.

# When updating this, also update the Pylon version in
# deb-installer-zip-readme.txt and the shim that is loaded with it.
if [[ $ARCH == x86_64 ]]; then
    FILE=pylon_linux-x86_64_26112.tar.gz
    SHA256=7a4540988b3fa021d456fe5473926d48cdb36b87cabe5afa3966256105b6535e
elif [[ $ARCH == aarch64 ]]; then
    FILE=pylon_linux-aarch64_26112.tar.gz
    SHA256=7bcbeae77450f8bad859d64708c0eed6d2c0fd7cd009881be66ad9884455c119
else
    echo "ERROR: unknown architecture"
    exit 1
fi

curl --show-error --fail --silent https://internal-static.strawlab.org/software/pylon/$FILE > /tmp/$FILE
echo "$SHA256  /tmp/$FILE" | sha256sum -c
mkdir /opt/pylon
tar -xzf /tmp/$FILE -C /opt/pylon --no-same-owner
rm /tmp/$FILE
