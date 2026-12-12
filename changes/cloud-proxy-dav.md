---
app: kantor
type: fix
---

## en

On Windows, Kantor now uses the system proxy (Settings › Network › Proxy, as set by proxy apps), and SOCKS proxies work in HTTPS_PROXY/ALL_PROXY, so Google Drive sign-in, cloud files, Paparan AI and updates work where those services are only reachable through a proxy. Local model servers such as Ollama are still reached directly. WebDAV addresses of services other than Nextcloud, such as Jianguoyun's https://dav.jianguoyun.com/dav or 123pan's …/webdav, are now used as typed instead of getting the Nextcloud path added.

## id

Di Windows, Kantor kini memakai proxy sistem (Pengaturan › Jaringan › Proxy, seperti yang diatur aplikasi proxy), dan proxy SOCKS berfungsi di HTTPS_PROXY/ALL_PROXY, sehingga masuk ke Google Drive, berkas cloud, Paparan AI, dan pembaruan berjalan di tempat layanan itu hanya bisa dijangkau lewat proxy. Server model lokal seperti Ollama tetap dihubungi langsung. Alamat WebDAV layanan selain Nextcloud, seperti https://dav.jianguoyun.com/dav milik Jianguoyun atau …/webdav milik 123pan, kini dipakai sesuai yang diketik alih-alih ditambahi jalur Nextcloud.
