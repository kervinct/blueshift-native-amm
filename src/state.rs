use pinocchio::{
    AccountView,
    account::{Ref, RefMut},
    error::ProgramError,
};

#[repr(C)]
pub struct Config {
    state: u8,
    seed: [u8; 8],
    authority: [u8; 32],
    mint_x: [u8; 32],
    mint_y: [u8; 32],
    fee: [u8; 2],
    config_bump: [u8; 1],
}
#[repr(u8)]
pub enum AmmState {
    Uninitialized = 0u8,
    Initialized = 1u8,
    Disabled = 2u8,
    WithdrawOnly = 3u8,
}
impl Config {
    pub const LEN: usize = size_of::<Config>();
    #[inline(always)]
    pub fn load(account_view: &AccountView) -> Result<Ref<Self>, ProgramError> {
        if account_view.data_len() != Self::LEN {
            return Err(ProgramError::InvalidAccountData);
        }
        if !account_view.owned_by(&crate::ID) {
            return Err(ProgramError::InvalidAccountOwner);
        }
        Ok(Ref::map(account_view.try_borrow()?, |data| unsafe {
            Self::from_bytes_unchecked(data)
        }))
    }
    #[inline(always)]
    pub unsafe fn load_unchecked(account_view: &AccountView) -> Result<&Self, ProgramError> {
        if account_view.data_len() != Self::LEN {
            return Err(ProgramError::InvalidAccountData);
        }
        if !account_view.owned_by(&crate::ID) {
            return Err(ProgramError::InvalidAccountOwner);
        }
        Ok(unsafe { Self::from_bytes_unchecked(account_view.borrow_unchecked()) })
    }
    #[inline(always)]
    pub fn load_mut(account_view: &AccountView) -> Result<RefMut<Self>, ProgramError> {
        if account_view.data_len() != Self::LEN {
            return Err(ProgramError::InvalidAccountData);
        }
        if !account_view.owned_by(&crate::ID) {
            return Err(ProgramError::InvalidAccountOwner);
        }
        Ok(RefMut::map(account_view.try_borrow_mut()?, |data| unsafe {
            Self::from_bytes_unchecked_mut(data)
        }))
    }
    #[allow(clippy::mut_from_ref)]
    #[inline(always)]
    pub unsafe fn load_mut_unchecked(
        account_view: &AccountView,
    ) -> Result<&mut Self, ProgramError> {
        if account_view.data_len() != Self::LEN {
            return Err(ProgramError::InvalidAccountData);
        }
        if !account_view.owned_by(&crate::ID) {
            return Err(ProgramError::InvalidAccountOwner);
        }
        Ok(unsafe { Self::from_bytes_unchecked_mut(account_view.borrow_unchecked_mut()) })
    }

    #[inline(always)]
    pub unsafe fn from_bytes_unchecked(bytes: &[u8]) -> &Self {
        unsafe { &*(bytes.as_ptr() as *const Config) }
    }
    #[inline(always)]
    pub unsafe fn from_bytes_unchecked_mut(bytes: &mut [u8]) -> &mut Self {
        unsafe { &mut *(bytes.as_mut_ptr() as *mut Config) }
    }
    #[inline(always)]
    pub fn state(&self) -> u8 {
        self.state
    }
    #[inline(always)]
    pub fn seed(&self) -> u64 {
        u64::from_le_bytes(self.seed)
    }
    #[inline(always)]
    pub fn authority(&self) -> &[u8; 32] {
        &self.authority
    }
    #[inline(always)]
    pub fn mint_x(&self) -> &[u8; 32] {
        &self.mint_x
    }
    #[inline(always)]
    pub fn mint_y(&self) -> &[u8; 32] {
        &self.mint_y
    }
    #[inline(always)]
    pub fn fee(&self) -> u16 {
        u16::from_le_bytes(self.fee)
    }
    #[inline(always)]
    pub fn config_bump(&self) -> [u8; 1] {
        self.config_bump
    }
    #[inline(always)]
    pub fn set_state(&mut self, state: u8) -> Result<(), ProgramError> {
        if state.ge(&(AmmState::WithdrawOnly as u8)) {
            return Err(ProgramError::InvalidAccountData);
        }
        self.state = state;
        Ok(())
    }
    #[inline(always)]
    pub fn set_fee(&mut self, fee: u16) -> Result<(), ProgramError> {
        if fee.ge(&10_000) {
            return Err(ProgramError::InvalidAccountData);
        }
        self.fee = fee.to_le_bytes();
        Ok(())
    }
    #[inline(always)]
    pub fn set_inner(
        &mut self,
        seed: u64,
        authority: [u8; 32],
        mint_x: [u8; 32],
        mint_y: [u8; 32],
        fee: u16,
        config_bump: [u8; 1],
    ) -> Result<(), ProgramError> {
        self.set_state(AmmState::Initialized as u8)?;
        self.seed = seed.to_le_bytes();
        self.authority = authority;
        self.mint_x = mint_x;
        self.mint_y = mint_y;
        self.set_fee(fee)?;
        self.config_bump = config_bump;
        Ok(())
    }
    #[inline(always)]
    pub fn has_authority(&self) -> Option<&[u8; 32]> {
        let chunks = unsafe { &*(self.authority().as_ptr() as *const [u64; 4]) };
        if chunks.iter().any(|&x| x != 0) {
            Some(self.authority())
        } else {
            None
        }
    }
}
