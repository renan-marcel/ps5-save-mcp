/*
 * ps5-saved: On-console PS5 savegame/config snapshot & rollback C shim.
 *
 * SPDX-License-Identifier: GPL-3.0-only
 */

#include <dirent.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define SNAP_BASE "/data/ps5-save-mcp/snapshots"

typedef struct {
    char name[52];
    char source[208];
    uint32_t files;
    uint64_t bytes;
} Ps5SnapInfo;

typedef struct {
    int32_t ok;
    uint32_t added;
    uint32_t removed;
    uint32_t modified;
    uint32_t unchanged;
} Ps5SaveDiff;

static int copy_file_atomic(const char *src, const char *dst, uint64_t *bytes_out) {
    int in_fd = open(src, O_RDONLY);
    if (in_fd < 0) return -1;
    char tmp[320];
    snprintf(tmp, sizeof(tmp), "%s.tmp", dst);
    int out_fd = open(tmp, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (out_fd < 0) {
        close(in_fd);
        return -1;
    }
    uint8_t buf[4096];
    ssize_t n;
    int rc = 0;
    uint64_t tot = 0;
    while ((n = read(in_fd, buf, sizeof(buf))) > 0) {
        ssize_t off = 0;
        while (off < n) {
            ssize_t w = write(out_fd, buf + off, (size_t)(n - off));
            if (w <= 0) { rc = -1; break; }
            off += w;
        }
        if (rc < 0) break;
        tot += (uint64_t)n;
    }
    if (n < 0) rc = -1;
    fsync(out_fd);
    close(out_fd);
    close(in_fd);
    if (rc == 0) {
        if (rename(tmp, dst) != 0) {
            unlink(tmp);
            return -1;
        }
        if (bytes_out) *bytes_out += tot;
    } else {
        unlink(tmp);
    }
    return rc;
}

static int copy_dir_flat_or_nested(const char *src, const char *dst, int depth, uint32_t *files_out, uint64_t *bytes_out) {
    if (depth > 3) return 0;
    mkdir(dst, 0755);
    DIR *d = opendir(src);
    if (!d) return -1;
    struct dirent *ent;
    int rc = 0;
    while ((ent = readdir(d)) != NULL) {
        if (ent->d_name[0] == '.') continue;
        if (strcmp(ent->d_name, "pin.txt") == 0) continue;
        char sp[300], dp[300];
        snprintf(sp, sizeof(sp), "%s/%s", src, ent->d_name);
        snprintf(dp, sizeof(dp), "%s/%s", dst, ent->d_name);
        struct stat st;
        if (stat(sp, &st) != 0) continue;
        if (S_ISDIR(st.st_mode)) {
            if (copy_dir_flat_or_nested(sp, dp, depth + 1, files_out, bytes_out) != 0) {
                rc = -1;
                break;
            }
        } else if (S_ISREG(st.st_mode)) {
            if (copy_file_atomic(sp, dp, bytes_out) != 0) {
                rc = -1;
                break;
            }
            if (files_out) (*files_out)++;
        }
    }
    closedir(d);
    return rc;
}

static void rm_tree(const char *path, int depth) {
    if (depth > 4) return;
    DIR *d = opendir(path);
    if (!d) {
        unlink(path);
        return;
    }
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL) {
        if (strcmp(ent->d_name, ".") == 0 || strcmp(ent->d_name, "..") == 0) continue;
        char child[320];
        snprintf(child, sizeof(child), "%s/%s", path, ent->d_name);
        struct stat st;
        if (stat(child, &st) == 0 && S_ISDIR(st.st_mode)) {
            rm_tree(child, depth + 1);
        } else {
            unlink(child);
        }
    }
    closedir(d);
    rmdir(path);
}

static void count_tree(const char *path, int depth, uint32_t *files, uint64_t *bytes) {
    if (depth > 3) return;
    DIR *d = opendir(path);
    if (!d) return;
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL) {
        if (ent->d_name[0] == '.') continue;
        char child[320];
        snprintf(child, sizeof(child), "%s/%s", path, ent->d_name);
        struct stat st;
        if (stat(child, &st) != 0) continue;
        if (S_ISDIR(st.st_mode)) {
            count_tree(child, depth + 1, files, bytes);
        } else if (S_ISREG(st.st_mode)) {
            (*files)++;
            *bytes += (uint64_t)st.st_size;
        }
    }
    closedir(d);
}

int32_t ps5_save_create_snapshot(const char *name, const char *src_dir, uint32_t *files_out, uint64_t *bytes_out) {
    mkdir("/data/ps5-save-mcp", 0755);
    mkdir(SNAP_BASE, 0755);
    char snap_dir[256], data_dir[280], meta_path[280];
    snprintf(snap_dir, sizeof(snap_dir), "%s/%s", SNAP_BASE, name);
    snprintf(data_dir, sizeof(data_dir), "%s/files", snap_dir);
    snprintf(meta_path, sizeof(meta_path), "%s/source.txt", snap_dir);

    rm_tree(snap_dir, 0);
    mkdir(snap_dir, 0755);

    uint32_t files = 0;
    uint64_t bytes = 0;
    if (copy_dir_flat_or_nested(src_dir, data_dir, 0, &files, &bytes) != 0) {
        return -1;
    }
    int fd = open(meta_path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd >= 0) {
        (void)write(fd, src_dir, strlen(src_dir));
        fsync(fd);
        close(fd);
    }
    if (files_out) *files_out = files;
    if (bytes_out) *bytes_out = bytes;
    return 0;
}

static int read_snap_source(const char *name, char *out, size_t cap) {
    char meta_path[280];
    snprintf(meta_path, sizeof(meta_path), "%s/%s/source.txt", SNAP_BASE, name);
    int fd = open(meta_path, O_RDONLY);
    if (fd < 0) return -1;
    ssize_t n = read(fd, out, cap - 1);
    close(fd);
    if (n <= 0) return -1;
    out[n] = '\0';
    while (n > 0 && (out[n - 1] == '\n' || out[n - 1] == '\r')) out[--n] = '\0';
    return 0;
}

int32_t ps5_save_restore_snapshot(const char *name, const char *override_target, uint32_t *files_out) {
    char target[224];
    if (override_target && override_target[0]) {
        snprintf(target, sizeof(target), "%s", override_target);
    } else if (read_snap_source(name, target, sizeof(target)) != 0) {
        return -1;
    }
    char data_dir[280];
    snprintf(data_dir, sizeof(data_dir), "%s/%s/files", SNAP_BASE, name);
    uint32_t files = 0;
    uint64_t bytes = 0;
    if (copy_dir_flat_or_nested(data_dir, target, 0, &files, &bytes) != 0) {
        return -1;
    }
    if (files_out) *files_out = files;
    return 0;
}

uint32_t ps5_save_list_snapshots(Ps5SnapInfo *out, uint32_t max_out) {
    DIR *d = opendir(SNAP_BASE);
    if (!d) return 0;
    uint32_t count = 0;
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL && count < max_out) {
        if (ent->d_name[0] == '.') continue;
        Ps5SnapInfo *dst = &out[count++];
        memset(dst, 0, sizeof(*dst));
        snprintf(dst->name, sizeof(dst->name), "%s", ent->d_name);
        (void)read_snap_source(ent->d_name, dst->source, sizeof(dst->source));
        char data_dir[280];
        snprintf(data_dir, sizeof(data_dir), "%s/%s/files", SNAP_BASE, ent->d_name);
        count_tree(data_dir, 0, &dst->files, &dst->bytes);
    }
    closedir(d);
    return count;
}

void ps5_save_diff_snapshot(const char *name, const char *override_target, Ps5SaveDiff *out) {
    memset(out, 0, sizeof(*out));
    char target[224];
    if (override_target && override_target[0]) {
        snprintf(target, sizeof(target), "%s", override_target);
    } else if (read_snap_source(name, target, sizeof(target)) != 0) {
        return;
    }
    char data_dir[280];
    snprintf(data_dir, sizeof(data_dir), "%s/%s/files", SNAP_BASE, name);

    DIR *sd = opendir(data_dir);
    if (!sd) return;
    struct dirent *ent;
    while ((ent = readdir(sd)) != NULL) {
        if (ent->d_name[0] == '.') continue;
        char sp[320], tp[320];
        snprintf(sp, sizeof(sp), "%s/%s", data_dir, ent->d_name);
        snprintf(tp, sizeof(tp), "%s/%s", target, ent->d_name);
        struct stat sst, tst;
        if (stat(sp, &sst) != 0 || !S_ISREG(sst.st_mode)) continue;
        if (stat(tp, &tst) != 0) {
            out->removed++;
        } else if (sst.st_size != tst.st_size) {
            out->modified++;
        } else {
            out->unchanged++;
        }
    }
    closedir(sd);

    DIR *td = opendir(target);
    if (td) {
        while ((ent = readdir(td)) != NULL) {
            if (ent->d_name[0] == '.') continue;
            char sp[320], tp[320];
            snprintf(sp, sizeof(sp), "%s/%s", data_dir, ent->d_name);
            snprintf(tp, sizeof(tp), "%s/%s", target, ent->d_name);
            struct stat sst, tst;
            if (stat(tp, &tst) != 0 || !S_ISREG(tst.st_mode)) continue;
            if (stat(sp, &sst) != 0) {
                out->added++;
            }
        }
        closedir(td);
    }
    out->ok = 1;
}

int32_t ps5_save_delete_snapshot(const char *name) {
    char snap_dir[256];
    snprintf(snap_dir, sizeof(snap_dir), "%s/%s", SNAP_BASE, name);
    struct stat st;
    if (stat(snap_dir, &st) != 0) return -1;
    rm_tree(snap_dir, 0);
    return 0;
}
