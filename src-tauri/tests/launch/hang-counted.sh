#!/bin/sh
echo started >> "${0%/*}/probes"
exec sleep 60
