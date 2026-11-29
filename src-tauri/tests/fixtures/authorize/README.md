`waiting.stderr` was captured from rclone v1.76.0 `authorize drive --auth-no-open-browser`.
`success.stdout` reproduces the block rclone prints after consent (fake token values); replace it
with a redacted capture when the manual Dropbox/Google login check runs.
