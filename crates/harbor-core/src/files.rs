//! Private files are created exclusively, with permissions set before writing.
use std::{fs::File, io, path::Path};

#[cfg(unix)]
pub fn create_private_file(path: impl AsRef<Path>) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(windows)]
pub use windows::create_private_file;
#[cfg(windows)]
pub(crate) use windows::{check_private, create_directory};

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        mem::{size_of, zeroed},
        os::windows::{
            ffi::OsStrExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
        ptr::{addr_of_mut, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{LocalFree, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Security::{
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            *,
        },
        Storage::FileSystem::{
            CreateDirectoryW, CreateFileW, CREATE_NEW, FILE_ALL_ACCESS, FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ,
        },
        System::{
            SystemServices::{
                ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE, SECURITY_DESCRIPTOR_REVISION,
            },
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };

    fn check(ok: i32) -> io::Result<()> {
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    // TOKEN_USER points into the same allocation. Keep it alive for the callback.
    fn with_user<T>(run: impl FnOnce(PSID) -> io::Result<T>) -> io::Result<T> {
        unsafe {
            let mut handle = null_mut();
            check(OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY,
                &mut handle,
            ))?;
            let token = OwnedHandle::from_raw_handle(handle);
            let mut size = 0;
            GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size);
            if size < size_of::<TOKEN_USER>() as u32 {
                return Err(io::Error::last_os_error());
            }
            let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
            let user = buffer.as_mut_ptr().cast::<TOKEN_USER>();
            check(GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                user.cast(),
                size,
                &mut size,
            ))?;
            run((*user).User.Sid)
        }
    }

    fn with_permissions<T>(
        create: impl FnOnce(&mut SECURITY_ATTRIBUTES) -> io::Result<T>,
    ) -> io::Result<T> {
        with_user(|sid| unsafe {
            // One explicit allow entry. Protect the DACL from parent directory inheritance.
            let mut storage = [0u32; 64];
            let acl = storage.as_mut_ptr().cast::<ACL>();
            check(InitializeAcl(
                acl,
                size_of_val(&storage) as u32,
                ACL_REVISION,
            ))?;
            check(AddAccessAllowedAce(acl, ACL_REVISION, FILE_ALL_ACCESS, sid))?;
            let mut descriptor: SECURITY_DESCRIPTOR = zeroed();
            let sd = addr_of_mut!(descriptor).cast();
            check(InitializeSecurityDescriptor(
                sd,
                SECURITY_DESCRIPTOR_REVISION,
            ))?;
            check(SetSecurityDescriptorOwner(sd, sid, 0))?;
            check(SetSecurityDescriptorDacl(sd, 1, acl, 0))?;
            check(SetSecurityDescriptorControl(
                sd,
                SE_DACL_PROTECTED,
                SE_DACL_PROTECTED,
            ))?;
            create(&mut SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            })
        })
    }

    pub fn create_private_file(path: impl AsRef<Path>) -> io::Result<File> {
        let path = path.as_ref();
        let wide = wide_path(path)?;
        let file = with_permissions(|sa| unsafe {
            let handle = CreateFileW(
                wide.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ,
                sa,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            Ok(File::from_raw_handle(handle))
        })?;
        // A filesystem without persistent ACLs must not receive the data.
        if let Err(error) = check_private(&file) {
            drop(file);
            let _ = std::fs::remove_file(path);
            return Err(error);
        }
        Ok(file)
    }

    fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
        let mut wide: Vec<_> = path.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        wide.push(0);
        Ok(wide)
    }

    pub(crate) fn create_directory(path: &Path) -> io::Result<()> {
        let wide = wide_path(path)?;
        with_permissions(|sa| unsafe { check(CreateDirectoryW(wide.as_ptr(), sa)) })
    }

    // Query the actual open handle, not a second lookup of its path. Reject
    // unknown ACE types rather than overlooking a grant to another user.
    pub(crate) fn check_private(file: &File) -> io::Result<()> {
        with_user(|sid| unsafe {
            let (mut owner, mut acl, mut descriptor) = (null_mut(), null_mut(), null_mut());
            let status = GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut acl,
                null_mut(),
                &mut descriptor,
            );
            if status != 0 {
                return Err(io::Error::from_raw_os_error(status as i32));
            }
            // All pointers returned by GetSecurityInfo live inside descriptor.
            let result = validate_acl(owner, acl, sid);
            LocalFree(descriptor);
            result
        })
    }

    unsafe fn validate_acl(owner: PSID, acl: *mut ACL, sid: PSID) -> io::Result<()> {
        let denied = || {
            io::Error::new(io::ErrorKind::PermissionDenied,
            "Soubor musí vlastnit aktuální uživatel a přístup smí mít jen on, SYSTEM a správci. Použijte NTFS.")
        };
        if owner.is_null() || EqualSid(owner, sid) == 0 || acl.is_null() || IsValidAcl(acl) == 0 {
            return Err(denied());
        }
        let mut user_allowed = false;
        for i in 0..(*acl).AceCount {
            let mut entry = null_mut();
            check(GetAce(acl, i.into(), &mut entry))?;
            match (*entry.cast::<ACE_HEADER>()).AceType as u32 {
                ACCESS_DENIED_ACE_TYPE => continue,
                ACCESS_ALLOWED_ACE_TYPE => {
                    let allowed =
                        addr_of_mut!((*entry.cast::<ACCESS_ALLOWED_ACE>()).SidStart).cast();
                    if EqualSid(allowed, sid) != 0 {
                        user_allowed = true;
                    } else if IsWellKnownSid(allowed, WinLocalSystemSid) == 0
                        && IsWellKnownSid(allowed, WinBuiltinAdministratorsSid) == 0
                    {
                        return Err(denied());
                    }
                }
                _ => return Err(denied()),
            }
        }
        if user_allowed {
            Ok(())
        } else {
            Err(denied())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn exclusive_private_file_round_trip() {
        let path =
            std::env::temp_dir().join(format!("harbor-čtení {}.txt", crate::new_profile_id()));
        let mut file = create_private_file(&path).unwrap();
        file.write_all("Příliš žluťoučký\r\n".as_bytes()).unwrap();
        drop(file);
        assert!(create_private_file(&path).is_err());
        let value = crate::cli::read_secret_file(&path).unwrap();
        assert_eq!(value.0.as_str(), "Příliš žluťoučký");
        std::fs::remove_file(path).unwrap();
    }
}
