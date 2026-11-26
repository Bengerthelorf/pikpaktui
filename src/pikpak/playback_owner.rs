use super::{PikPak, SessionToken};
use anyhow::{Result, ensure};
use std::cell::RefCell;

#[derive(Debug, thiserror::Error)]
#[error("the signed-in PikPak account changed")]
pub struct PlaybackOwnerChanged;

#[derive(Debug, thiserror::Error)]
#[error("the signed-in PikPak account has no stable user ID")]
pub struct PlaybackOwnerUnavailable;

// All authenticated requests and their retries run synchronously on the calling
// thread. Keep the expected subject across nested token and captcha refreshes.
thread_local! {
    static OWNER: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn sign_in_required() -> anyhow::Error {
    #[cfg(pikpak_android_jni)]
    {
        super::SignInRequired.into()
    }
    #[cfg(not(pikpak_android_jni))]
    {
        anyhow::anyhow!("not logged in, please login first")
    }
}

fn stable_id(id: &str) -> Result<&str> {
    ensure!(!id.trim().is_empty(), PlaybackOwnerUnavailable);
    Ok(id)
}

#[cfg(not(pikpak_android_jni))]
pub(super) fn is_scoped() -> bool {
    OWNER.with_borrow(Option::is_some)
}

// Validate the same session snapshot used to choose the bearer, including a
// freshly rotated token before saving it and the locked reload for captcha writes.
pub(super) fn check_session(session: Option<&SessionToken>) -> Result<()> {
    OWNER.with_borrow(|expected| {
        if let Some(expected) = expected {
            let session = session.ok_or_else(sign_in_required)?;
            ensure!(
                stable_id(&session.user_id)? == expected,
                PlaybackOwnerChanged
            );
        }
        Ok(())
    })
}

impl PikPak {
    pub fn playback_owner(&self) -> Result<String> {
        let session = self.load_session()?.ok_or_else(sign_in_required)?;
        let owner = stable_id(&session.user_id)?;
        ensure!(
            self.user_id.is_empty() || self.user_id == owner,
            PlaybackOwnerChanged
        );
        Ok(session.user_id)
    }

    pub(crate) fn with_playback_owner<T>(
        &self,
        owner: &str,
        work: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        struct Restore(Option<String>);
        impl Drop for Restore {
            fn drop(&mut self) {
                OWNER.replace(self.0.take());
            }
        }

        stable_id(owner)?;
        // This first check also enforces any enclosing owner's scope.
        ensure!(self.playback_owner()? == owner, PlaybackOwnerChanged);
        let _restore = Restore(OWNER.replace(Some(owner.to_owned())));
        let result = work()?;
        // A switch while the response was in flight invalidates it for this caller.
        self.playback_owner()?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pikpak::{
        accept_test_connection,
        parity_tests::scripted_server,
        read_test_http_request,
        tests::{temp_test_dir, test_client, write_response},
    };
    use std::{fs, net::TcpListener, thread};

    #[test]
    fn missing_and_replaced_subjects_do_not_open_a_playback_scope() {
        let dir = temp_test_dir("playback-subject");
        let path = dir.join("session.json");
        let mut client = test_client(String::new(), path.clone());
        assert!(
            client
                .playback_owner()
                .unwrap_err()
                .is::<PlaybackOwnerUnavailable>()
        );
        client
            .update_session(|s| s.user_id = "alice".into())
            .unwrap();
        client.user_id = "alice".into();
        assert_eq!(client.playback_owner().unwrap(), "alice");
        assert!(
            client
                .with_playback_owner::<()>("bob", || panic!("stale callback executed"))
                .unwrap_err()
                .is::<PlaybackOwnerChanged>()
        );
        client.update_session(|s| s.user_id = "bob".into()).unwrap();
        #[cfg(pikpak_android_jni)]
        assert_eq!(client.initialized_session(&path).unwrap(), None);
        assert!(
            client
                .playback_owner()
                .unwrap_err()
                .is::<PlaybackOwnerChanged>()
        );
        let bob = PikPak::with_session_path(path.clone()).unwrap();
        #[cfg(pikpak_android_jni)]
        assert_eq!(bob.initialized_session(&path).unwrap(), Some(true));
        assert_eq!(bob.playback_owner().unwrap(), "bob");
        assert!(
            bob.with_playback_owner("alice", || Ok(()))
                .unwrap_err()
                .is::<PlaybackOwnerChanged>()
        );
        fs::remove_file(path).unwrap();
        let error = bob.playback_owner().unwrap_err();
        #[cfg(pikpak_android_jni)]
        assert!(error.is::<crate::pikpak::SignInRequired>());
        #[cfg(not(pikpak_android_jni))]
        assert!(error.to_string().contains("not logged in"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn subject_mismatch_during_token_rotation_preserves_the_saved_session() {
        let (base, _, server) = scripted_server(vec![
            (
                200,
                r#"{"access_token":"foreign","refresh_token":"wrong","expires_in":3600,"sub":"bob"}"#,
            ),
            (
                200,
                r#"{"access_token":"rotated","refresh_token":"new","expires_in":3600}"#,
            ),
        ]);
        let dir = temp_test_dir("playback-token-rotation");
        let mut client = test_client(base.clone(), dir.join("session.json"));
        client.auth_base_url = base;
        client
            .update_session(|s| {
                s.user_id = "alice".into();
                s.expires_at_unix = 0;
            })
            .unwrap();
        let refresh = || client.with_playback_owner("alice", || client.access_token());
        assert!(refresh().unwrap_err().is::<PlaybackOwnerChanged>());
        let saved = client.load_session().unwrap().unwrap();
        assert_eq!(saved.user_id, "alice");
        assert_eq!(saved.access_token, "test-access");
        assert_eq!(saved.refresh_token, "test-refresh");
        // The service may omit sub during an otherwise valid rotation.
        assert_eq!(refresh().unwrap(), "rotated");
        assert_eq!(client.playback_owner().unwrap(), "alice");
        server.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn account_switch_in_flight_blocks_credential_retry_captcha_save_and_stale_results() {
        for (captcha, status, body) in [
            (false, 401, r#"{"error":"UNAUTHENTICATED"}"#),
            (false, 200, r#"{"events":[]}"#),
            (
                true,
                200,
                r#"{"captcha_token":"alice-captcha","expires_in":3600}"#,
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let dir = temp_test_dir("playback-in-flight");
            let path = dir.join("session.json");
            let mut client = test_client(base.clone(), path.clone());
            client.auth_base_url = base;
            client.user_id = "alice".into();
            client
                .update_session(|s| s.user_id = "alice".into())
                .unwrap();
            if captcha {
                client.device_id = "device".into();
            }

            let server = thread::spawn(move || {
                let mut socket = accept_test_connection(&listener).unwrap();
                let request = read_test_http_request(&mut socket).unwrap().to_lowercase();
                assert!(request.contains("authorization: bearer test-access"));
                let expected_path = if captcha {
                    "post /v1/shield/captcha/init"
                } else {
                    "get /drive/v1/events"
                };
                assert!(request.starts_with(expected_path));
                let other = PikPak::with_session_path(path).unwrap();
                other
                    .update_session(|s| {
                        s.user_id = "bob".into();
                        s.access_token = "bob-token".into();
                        s.captcha_token = "bob-captcha".into();
                    })
                    .unwrap();
                write_response(&mut socket, status, "fixture", body.as_bytes());
            });
            let error = client
                .with_playback_owner("alice", || client.events_page(1, true, None))
                .unwrap_err();
            assert!(error.is::<PlaybackOwnerChanged>(), "{error:#}");
            server.join().unwrap();
            let bob = client.load_session().unwrap().unwrap();
            assert_eq!(bob.user_id, "bob");
            assert_eq!(bob.access_token, "bob-token");
            assert_eq!(bob.captcha_token, "bob-captcha");
            assert!(client.captcha_snapshot().0.is_empty());
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
